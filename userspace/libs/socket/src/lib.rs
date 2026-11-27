//! Socket API wrappers.
#![no_std]

extern crate alloc;

pub mod icmp;
mod socket;

pub use socket::{Socket, SocketProtocol};

use bindings_NetStack::NetStack as BindingNetStack;
use libc::handle::Handle;
use rtl::error::ErrorType;
use spin::Once;

static NETSTACK: Once<BindingNetStack> = Once::new();

/// # Safety
/// `handle` must refer to a NetStack server.
pub async unsafe fn init(handle: Handle) -> Result<(), ErrorType> {
    let netstack = BindingNetStack::new(handle).await?;

    NETSTACK.call_once(|| netstack);
    Ok(())
}

pub async fn socket<P: SocketProtocol>() -> Result<Socket<P>, ErrorType> {
    let response = NETSTACK.get().unwrap().Socket(P::PROTO).await?;

    unsafe { Socket::new(response.socket).await }
}

include!(concat!(env!("OUT_DIR"), "/netstack.rs"));
