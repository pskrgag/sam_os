use super::endpoint::Endpoint;
use super::executor::{Waiter, WaiterState};
use alloc::sync::Arc;
use core::future::Future;
use core::pin::Pin;
use core::task::{Context, Poll};
use libc::handle::Handle;
use libc::server::{Request as LibcRequest, Server as LibcServer};
use libc::vmm::vm_object::VmObject;
use rtl::error::ErrorType;
use rtl::signal::Signal;

pub struct Request {
    pub vm_obj: VmObject,
    pub endpoint: Endpoint,
}

impl Request {
    fn new(request: LibcRequest) -> Self {
        Self {
            vm_obj: request.vm_obj,
            endpoint: Endpoint::from_endpoint(request.endpoint),
        }
    }
}

pub struct Server {
    server: LibcServer,
}

struct ConnectionFuture<'a> {
    server: &'a Server,
    state: Option<Arc<WaiterState>>,
}

impl Future for ConnectionFuture<'_> {
    type Output = Result<Request, ErrorType>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let cur = self.get_mut();

        match cur.server.try_wait_connection() {
            Ok(request) => Poll::Ready(Ok(request)),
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
                        unsafe { cur.server.handle().as_raw() },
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

impl Drop for ConnectionFuture<'_> {
    fn drop(&mut self) {
        if let Some(ref state) = self.state {
            state.cancel();
        }
    }
}

impl Server {
    pub unsafe fn new(h: Handle) -> Self {
        Self::from_server(unsafe { LibcServer::new(h) })
    }

    pub fn from_server(server: LibcServer) -> Self {
        Self { server }
    }

    pub fn create() -> Result<Self, ErrorType> {
        LibcServer::create().map(Self::from_server)
    }

    pub fn handle(&self) -> &Handle {
        self.server.handle()
    }

    pub fn connect_handle(&self) -> Result<Handle, ErrorType> {
        self.server.connect_handle()
    }

    pub fn connect(&self, vm_obj: &VmObject) -> Result<Endpoint, ErrorType> {
        self.server.connect(vm_obj).map(Endpoint::from_endpoint)
    }

    pub fn try_wait_connection(&self) -> Result<Request, ErrorType> {
        self.server.try_wait_connection().map(Request::new)
    }

    pub async fn wait_connection(&self) -> Result<Request, ErrorType> {
        ConnectionFuture {
            server: self,
            state: None,
        }
        .await
    }
}
