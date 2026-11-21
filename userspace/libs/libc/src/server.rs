use crate::endpoint::Endpoint;
use crate::factory::factory;
use crate::handle::Handle;
use crate::syscalls::Syscall;
use crate::vmm::vm_object::VmObject;
use rtl::error::ErrorType;
use rtl::ipc::server::Request as RawRequest;

pub struct Request {
    pub vm_obj: VmObject,
    /// Server side of the connected endpoint pair.
    pub endpoint: Endpoint,
}

impl Request {
    unsafe fn new(request: RawRequest) -> Self {
        Self {
            vm_obj: unsafe { VmObject::new(Handle::new(request.vm_obj)) },
            endpoint: unsafe { Endpoint::new(Handle::new(request.endpoint)) },
        }
    }
}

pub struct Server {
    h: Handle,
}

impl Server {
    pub unsafe fn new(h: Handle) -> Self {
        Self { h }
    }

    pub fn create() -> Result<Self, ErrorType> {
        factory().create_server()
    }

    pub fn handle(&self) -> &Handle {
        &self.h
    }

    /// Creates a CONNECT-only handle for service discovery.
    pub fn connect_handle(&self) -> Result<Handle, ErrorType> {
        Syscall::server_connect_handle(&self.h)
    }

    /// Creates a pair, queues its server side, and returns the client side.
    /// Success means submission. The server acknowledges acceptance through the endpoint.
    pub fn connect(&self, vm_obj: &VmObject) -> Result<Endpoint, ErrorType> {
        Syscall::server_connect(&self.h, vm_obj.handle()).map(|h| unsafe { Endpoint::new(h) })
    }

    /// Waits for a connection request.
    pub fn wait_connection(&self) -> Result<Request, ErrorType> {
        let mut request = RawRequest::new();

        Syscall::server_wait_connection(&self.h, &mut request)?;
        Ok(unsafe { Request::new(request) })
    }

    pub fn try_wait_connection(&self) -> Result<Request, ErrorType> {
        let mut request = RawRequest::new();

        Syscall::server_try_wait_connection(&self.h, &mut request)?;
        Ok(unsafe { Request::new(request) })
    }
}
