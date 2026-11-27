use super::bindings_NameServer::NameServer;
use crate::driver::Nic;
use alloc::boxed::Box;
use alloc::sync::Arc;
use bindings_Nic::{MacRx, Nic as NicBindings, NicRequest, NicResponse, ReceiveRx, SendRx};
use rokio::server::Server;
use rtl::error::ErrorType;

pub async fn start_server(nic: Box<dyn Nic>, ns: NameServer) -> Result<(), ErrorType> {
    let server = Server::create()?;
    let nic = Arc::new(nic);

    ns.Register("nic".try_into().unwrap(), &server.connect_handle()?)
        .await
        .expect("Failed to register handle in nameserver");

    NicBindings::for_each(server, move |req| {
        let nic = nic.clone();

        async move {
            match req {
                NicRequest::Receive(_) => {
                    let data = nic.receive_frame().await?;

                    Ok(NicResponse::Receive(ReceiveRx { data }))
                }
                NicRequest::Send(value) => {
                    nic.send_frame(&value.data)?;
                    Ok(NicResponse::Send(SendRx {}))
                }
                NicRequest::Mac(_) => {
                    let mac = nic.mac();

                    Ok(NicResponse::Mac(MacRx { mac: mac.into() }))
                }
            }
        }
    })
    .await
}

include!(concat!(env!("OUT_DIR"), "/nic.rs"));
