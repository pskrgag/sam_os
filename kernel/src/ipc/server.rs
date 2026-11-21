use super::endpoint::Endpoint;
use crate::mm::vmm::vmo::VmObject;
use crate::object::KernelObjectBase;
use crate::object::capabilities::{Capability, CapabilityMask};
use crate::object::handle::Handle;
use crate::sched::current::get_current;
use crate::sync::{Spinlock, WaitQueue};
use crate::tasks::task::Task;
use alloc::collections::LinkedList;
use alloc::sync::{Arc, Weak};
use core::future::{Future, poll_fn};
use core::task::Poll;
use rtl::error::ErrorType;
use rtl::signal::Signal;

crate::kernel_object!(
    Server,
    (Signal::MessageReady | Signal::PeerDied).into(),
    close
);

pub struct Request {
    pub vm_obj: Handle,
    pub endpoint: Handle,
}

pub struct Server {
    base: KernelObjectBase,
    task: Weak<Task>,
    queue: WaitQueue<Request>,
    closed: Spinlock<bool>,
}

impl Server {
    pub fn full_caps() -> CapabilityMask {
        CapabilityMask::from(Capability::Wait | Capability::Connect)
    }

    pub fn new() -> Option<Arc<Self>> {
        let task = get_current().task();

        Arc::try_new(Self {
            base: KernelObjectBase::new(),
            queue: WaitQueue::new(),
            task: Arc::downgrade(&task),
            closed: Spinlock::new(false),
        })
        .ok()
    }

    pub fn connect(&self, vm_obj: &Arc<VmObject>) -> Result<Handle, ErrorType> {
        let _task = self.task.upgrade().ok_or(ErrorType::TaskDead)?;
        let (client, server) = Endpoint::pair().ok_or(ErrorType::NoMemory)?;
        let client = Handle::new(client, Endpoint::full_caps());
        let mut requests = LinkedList::new();

        requests.push_back(Request {
            vm_obj: Handle::new(vm_obj.clone(), CapabilityMask::any()),
            endpoint: Handle::new(server, Endpoint::full_caps()),
        });

        let closed = self.closed.lock();

        if *closed {
            return Err(ErrorType::PeerDied);
        }

        self.queue.append(&mut requests);
        drop(closed);
        self.update_message_signal();

        Ok(client)
    }

    pub fn is_owner(&self, task: &Arc<Task>) -> bool {
        Weak::ptr_eq(&self.task, &Arc::downgrade(task))
    }

    fn update_message_signal(&self) {
        self.signal_clear(Signal::MessageReady.into());

        if !self.queue.is_empty() {
            self.signal_fire(Signal::MessageReady.into());
        }
    }

    pub fn try_wait_connection(&self) -> Result<Request, ErrorType> {
        let request = self.queue.try_consume();
        self.update_message_signal();

        if let Some(request) = request {
            return Ok(request);
        }

        if self.signals().contains(Signal::PeerDied) {
            return Err(ErrorType::PeerDied);
        }

        Err(ErrorType::WouldBlock)
    }

    pub async fn wait_connection(&self) -> Result<Request, ErrorType> {
        let mut request = core::pin::pin!(self.queue.consume());
        let mut closed = core::pin::pin!(self.wait_signal(Signal::PeerDied.into()));

        let request = poll_fn(|cx| {
            if let Poll::Ready(result) = request.as_mut().poll(cx) {
                return Poll::Ready(result);
            }

            match closed.as_mut().poll(cx) {
                Poll::Ready(Ok(())) => {
                    Poll::Ready(self.queue.try_consume().ok_or(ErrorType::PeerDied))
                }
                Poll::Ready(Err(error)) => Poll::Ready(Err(error)),
                Poll::Pending => Poll::Pending,
            }
        })
        .await?;

        self.update_message_signal();
        Ok(request)
    }

    fn close(&self) {
        let requests = {
            let mut closed = self.closed.lock();

            if *closed {
                return;
            }

            *closed = true;
            self.queue.take_all()
        };

        drop(requests);
        self.signal_clear(Signal::MessageReady.into());
        self.signal_fire(Signal::PeerDied.into());
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.close();
    }
}
