use super::handle_table::HandleTable;
use alloc::sync::Arc;
use bindings_NameServer::{GetRx, NameServer, NameServerRequest, NameServerResponse, RegisterRx};
use rokio::server::Server;
use rtl::error::ErrorType;

pub async fn start(server: Server, table: Arc<HandleTable>) -> Result<(), ErrorType> {
    println!("Starting nameserver...");

    NameServer::for_each(server, move |request| {
        let table = table.clone();

        async move {
            match request {
                NameServerRequest::Register(value) => {
                    println!("Nameserver: Register '{}'", value.name);
                    table.insert(value.name, value.handle);
                    Ok(NameServerResponse::Register(RegisterRx {}))
                }
                NameServerRequest::Get(value) => {
                    let handle = table.get(&value.name).await.clone_handle()?;
                    println!("Nameserver: Get '{}'", value.name);
                    Ok(NameServerResponse::Get(GetRx { handle }))
                }
            }
        }
    })
    .await
}

include!(concat!(env!("OUT_DIR"), "/nameserver.rs"));
