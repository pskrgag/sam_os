use super::NetStack as NetworkStack;
use crate::bindings_NameServer::NameServer;
use crate::socket::{Socket, SocketOps, server};
use alloc::sync::Arc;
pub(crate) use bindings_NetStack::{
    Address, ReceiveRx, SendToRx, Socket as SocketBindings, SocketRequest, SocketResponse,
};
use bindings_NetStack::{NetStack, NetStackRequest, NetStackResponse, SocketRx};
use rokio::server::Server;
use rtl::error::ErrorType;

pub async fn serve(netstack: Arc<NetworkStack>, ns: NameServer) -> Result<(), ErrorType> {
    let server = Server::create()?;

    ns.Register("netstack".try_into().unwrap(), &server.connect_handle()?)
        .await
        .expect("Failed to register handle in nameserver");

    NetStack::for_each(server, move |req| {
        let netstack = netstack.clone();

        async move {
            match req {
                NetStackRequest::Socket(_) => {
                    let sock = Socket::new(super::inet::icmp::IcmpSocket::new(), netstack);

                    let (handler, handle) = server::new(sock)?;

                    rokio::executor::spawn(handler);
                    Ok(NetStackResponse::Socket(SocketRx { socket: handle }))
                }
            }
        }
    })
    .await
}

include!(concat!(env!("OUT_DIR"), "/netstack.rs"));
