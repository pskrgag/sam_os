use crate::object::KernelObjectBase;
use crate::object::capabilities::{Capability, CapabilityMask};
use crate::object::handle::Handle;
use crate::sched::current::get_current;
use crate::sync::{Spinlock, WaitQueue};
use alloc::collections::LinkedList;
use alloc::sync::{Arc, Weak};
use core::future::{Future, poll_fn};
use core::task::Poll;
use rtl::error::ErrorType;
use rtl::ipc::endpoint::MESSAGE_HANDLES;
use rtl::signal::Signal;
use spin::Once;

crate::kernel_object!(
    Endpoint,
    (Signal::MessageReady | Signal::PeerDied).into(),
    close
);

pub use rtl::ipc::endpoint::Message;

pub struct QueuedMessage {
    pub words: [usize; 5],
    pub handles: [Option<Handle>; MESSAGE_HANDLES],
}

pub struct Endpoint {
    base: KernelObjectBase,
    peer: Once<Weak<Endpoint>>,
    queue: WaitQueue<QueuedMessage>,
    closed: Arc<Spinlock<[bool; 2]>>,
    side: u8,
}

impl Endpoint {
    pub fn full_caps() -> CapabilityMask {
        CapabilityMask::from(Capability::Send | Capability::Receive | Capability::Wait)
    }

    pub(super) fn pair() -> Option<(Arc<Self>, Arc<Self>)> {
        let closed = Arc::try_new(Spinlock::new([false; 2])).ok()?;

        let first = Arc::try_new(Self {
            base: KernelObjectBase::new(),
            peer: Once::new(),
            queue: WaitQueue::new(),
            closed: closed.clone(),
            side: 0,
        })
        .ok()?;

        let second = Arc::try_new(Self {
            base: KernelObjectBase::new(),
            peer: Once::new(),
            queue: WaitQueue::new(),
            closed,
            side: 1,
        })
        .ok()?;

        first.peer.call_once(|| Arc::downgrade(&second));
        second.peer.call_once(|| Arc::downgrade(&first));

        Some((first, second))
    }

    async fn push_message(self: Arc<Self>, msg: Message) -> Result<(), ErrorType> {
        let sender = get_current().task();
        let table = sender.handle_table().await?;
        let mut handles: [Option<Handle>; MESSAGE_HANDLES] = core::array::from_fn(|_| None);

        for (slot, handle) in core::iter::zip(handles.iter_mut(), msg.handles()) {
            let handle = table
                .find_raw_handle(*handle)
                .ok_or(ErrorType::InvalidHandle)?
                .clone();

            let object = handle.obj_poly().ok_or(ErrorType::InvalidHandle)?;

            if object.as_any().is::<Self>() {
                return Err(ErrorType::InvalidHandle);
            }

            *slot = Some(handle);
        }

        drop(table);

        let queued = QueuedMessage {
            words: msg.words,
            handles,
        };

        let mut messages = LinkedList::new();
        messages.push_back(queued);

        // Enqueue must finish before either side closes, or fail after closure.
        let closed = self.closed.lock();

        if closed.iter().any(|x| *x) {
            return Err(ErrorType::PeerDied);
        }

        self.queue.append(&mut messages);
        drop(closed);
        self.update_message_signal();

        Ok(())
    }

    pub async fn send(self: Arc<Self>, msg: Message) -> Result<(), ErrorType> {
        msg.validate()?;

        let peer = self
            .peer
            .get()
            .unwrap()
            .upgrade()
            .ok_or(ErrorType::PeerDied)?;

        peer.push_message(msg).await
    }

    fn update_message_signal(&self) {
        self.signal_clear(Signal::MessageReady.into());

        if !self.queue.is_empty() {
            self.signal_fire(Signal::MessageReady.into());
        }
    }

    pub fn try_receive(&self) -> Result<QueuedMessage, ErrorType> {
        let message = self.queue.try_consume();
        self.update_message_signal();

        if let Some(message) = message {
            return Ok(message);
        }

        if self.signals().contains(Signal::PeerDied) {
            return Err(ErrorType::PeerDied);
        }

        Err(ErrorType::WouldBlock)
    }

    pub async fn receive(&self) -> Result<QueuedMessage, ErrorType> {
        let mut message = core::pin::pin!(self.queue.consume());
        let mut died = core::pin::pin!(self.wait_signal(Signal::PeerDied.into()));

        let message = poll_fn(|cx| {
            if let Poll::Ready(result) = message.as_mut().poll(cx) {
                return Poll::Ready(result);
            }

            match died.as_mut().poll(cx) {
                Poll::Ready(Ok(())) => {
                    Poll::Ready(self.queue.try_consume().ok_or(ErrorType::PeerDied))
                }
                Poll::Ready(Err(error)) => Poll::Ready(Err(error)),
                Poll::Pending => Poll::Pending,
            }
        })
        .await?;

        self.update_message_signal();
        Ok(message)
    }

    fn close(&self) {
        let messages = {
            let mut closed = self.closed.lock();

            if closed[self.side as usize] {
                return;
            }

            closed[self.side as usize] = true;
            self.queue.take_all()
        };

        drop(messages);
        self.signal_clear(Signal::MessageReady.into());
        self.signal_fire(Signal::PeerDied.into());

        if let Some(peer) = self.peer.get().and_then(Weak::upgrade) {
            peer.signal_fire(Signal::PeerDied.into());
        }
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        self.close();
    }
}
