use crate::bindings_NetStack::{Address, Proto, Socket as BindingSocket};
use core::marker::PhantomData;
use heapless::Vec;
use libc::handle::Handle;
use net::ipv4::IPv4;
use rtl::error::ErrorType;

pub trait SocketProtocol {
    const PROTO: Proto;
}

pub struct Socket<P: SocketProtocol> {
    receive: BindingSocket,
    transmit: BindingSocket,
    protocol: PhantomData<P>,
}

impl<P: SocketProtocol> Socket<P> {
    /// # Safety
    /// `handle` must refer to a Socket server.
    pub(crate) async unsafe fn new(handle: Handle) -> Result<Self, ErrorType> {
        let receive = BindingSocket::new(handle).await?;
        let transmit = receive.try_clone().await?;

        Ok(Self {
            receive,
            transmit,
            protocol: PhantomData,
        })
    }

    pub(crate) async fn send_to_raw(
        &self,
        address: IPv4,
        data: Vec<u8, 4096>,
    ) -> Result<usize, ErrorType> {
        let address = Address {
            ipv4: u32::from_ne_bytes(address.as_slice().try_into().unwrap()),
        };

        Ok(self
            .transmit
            .SendTo(address, data.len(), data.into_iter().collect())
            .await?
            .sent)
    }

    pub(crate) async fn recv_from_raw(
        &self,
        data: &mut Vec<u8, 4096>,
        count: usize,
    ) -> Result<(usize, IPv4), ErrorType> {
        let res = self.receive.Receive(count).await?;

        if res.read > res.data.len() || res.read > count {
            return Err(ErrorType::InvalidArgument);
        }

        data.clear();
        data.extend_from_slice(&res.data)
            .map_err(|_| ErrorType::BufferTooBig)?;
        Ok((res.read, IPv4::from(res.address.ipv4)))
    }
}
