use super::executor::{Waiter, WaiterState};
use alloc::sync::Arc;
use core::future::Future;
use core::pin::Pin;
use core::task::{Context, Poll};
use libc::endpoint::Endpoint as LibcEndpoint;
use libc::handle::Handle;
use rtl::error::ErrorType;
use rtl::ipc::endpoint::{MESSAGE_HANDLES, MESSAGE_WORDS};
use rtl::signal::Signal;

pub use libc::endpoint::Message;

pub struct ReceivedMessage {
    pub words: [usize; MESSAGE_WORDS],
    pub handles: [Option<Handle>; MESSAGE_HANDLES],
}

impl ReceivedMessage {
    fn new(message: Message) -> Self {
        let mut handles = core::array::from_fn(|_| None);

        for (slot, handle) in core::iter::zip(handles.iter_mut(), message.handles()) {
            *slot = Some(Handle::new(*handle));
        }

        Self {
            words: message.words,
            handles,
        }
    }
}

pub struct Endpoint {
    endpoint: LibcEndpoint,
}

struct RecvFuture<'a> {
    endpoint: &'a Endpoint,
    state: Option<Arc<WaiterState>>,
}

impl Future for RecvFuture<'_> {
    type Output = Result<ReceivedMessage, ErrorType>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let cur = self.get_mut();

        match cur.endpoint.try_receive() {
            Ok(message) => Poll::Ready(Ok(message)),
            Err(ErrorType::WouldBlock) => {
                if let Some(ref state) = cur.state {
                    if !state.completed() && state.will_wake(cx.waker()) {
                        return Poll::Pending;
                    }

                    state.cancel();
                }

                let state = WaiterState::new(cx.waker().clone());
                for signal in [Signal::MessageReady, Signal::PeerDied] {
                    let waiter = Waiter::new(
                        unsafe { cur.endpoint.handle().as_raw() },
                        signal.into(),
                        state.clone(),
                    );

                    super::executor::current_runtime().add_wait(waiter);
                }

                cur.state = Some(state);
                Poll::Pending
            }
            Err(error) => Poll::Ready(Err(error)),
        }
    }
}

impl Drop for RecvFuture<'_> {
    fn drop(&mut self) {
        if let Some(ref state) = self.state {
            state.cancel();
        }
    }
}

impl Endpoint {
    pub unsafe fn new(h: Handle) -> Self {
        Self::from_endpoint(unsafe { LibcEndpoint::new(h) })
    }

    pub fn from_endpoint(endpoint: LibcEndpoint) -> Self {
        Self { endpoint }
    }

    pub fn handle(&self) -> &Handle {
        self.endpoint.handle()
    }

    pub fn send(&self, message: &Message) -> Result<(), ErrorType> {
        self.endpoint.send(message)
    }

    pub fn try_receive(&self) -> Result<ReceivedMessage, ErrorType> {
        self.endpoint.try_receive().map(ReceivedMessage::new)
    }

    pub async fn receive(&self) -> Result<ReceivedMessage, ErrorType> {
        RecvFuture {
            endpoint: self,
            state: None,
        }
        .await
    }
}
