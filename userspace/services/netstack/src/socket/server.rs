use super::{Socket as NetSocket, SocketOps};
use crate::netstack::server::{
    Address, ReceiveRx, SendToRx, SocketBindings, SocketRequest, SocketResponse,
};
use alloc::sync::Arc;
use core::future::Future;
use libc::handle::Handle;
use rokio::server::Server;
use rtl::error::ErrorType;

pub fn new<S: SocketOps + Sync + 'static>(
    socket: Arc<NetSocket<S>>,
) -> Result<(impl Future<Output = Result<(), ErrorType>>, Handle), ErrorType> {
    let server = Server::create()?;
    let raw_handle = server.connect_handle()?;

    Ok((
        SocketBindings::for_each(server, move |req| {
            let socket = socket.clone();

            async move {
                match req {
                    SocketRequest::SendTo(value) => {
                        let data = value
                            .data
                            .get(..value.size)
                            .ok_or(ErrorType::BufferTooSmall)?;

                        socket.send_to(value.address.ipv4.into(), data).await?;
                        Ok(SocketResponse::SendTo(SendToRx { sent: 0 }))
                    }
                    SocketRequest::Receive(value) => {
                        if value.size > 4096 {
                            return Err(ErrorType::BufferTooBig);
                        }

                        let mut data = vec![0; value.size];
                        let (size, address) = socket.recv_from(&mut data).await?;

                        data.truncate(size);
                        Ok(SocketResponse::Receive(ReceiveRx {
                            data,
                            read: size,
                            address: Address {
                                ipv4: u32::from_ne_bytes(address.as_slice().try_into().unwrap()),
                            },
                        }))
                    }
                }
            }
        }),
        raw_handle,
    ))
}
