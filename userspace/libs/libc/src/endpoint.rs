use crate::handle::Handle;
use crate::syscalls::Syscall;
use rtl::error::ErrorType;

pub use rtl::ipc::endpoint::Message;

pub struct Endpoint {
    h: Handle,
}

impl Endpoint {
    pub unsafe fn new(h: Handle) -> Self {
        Self { h }
    }

    pub fn handle(&self) -> &Handle {
        &self.h
    }

    pub fn send(&self, message: &Message) -> Result<(), ErrorType> {
        Syscall::endpoint_send(&self.h, message)
    }

    /// Waits for a message or peer closure.
    pub fn receive(&self) -> Result<Message, ErrorType> {
        let mut message = Message::new([0; 5]);

        Syscall::endpoint_receive(&self.h, &mut message)?;
        Ok(message)
    }

    /// Returns WouldBlock when no message is available and the peer is alive.
    pub fn try_receive(&self) -> Result<Message, ErrorType> {
        let mut message = Message::new([0; 5]);

        Syscall::endpoint_try_receive(&self.h, &mut message)?;
        Ok(message)
    }
}
