#![no_std]
#![no_main]

use bindings_BlkDev::BlkDev;
use bindings_NameServer::NameServer;
use bindings_Vfs::{RootRx, Vfs, VfsRequest, VfsResponse};
use libc::handle::Handle;
use rokio::server::Server;
use rtl::error::ErrorType;

mod fs;
mod vfs;

#[rokio::main]
async fn main(root: Option<Handle>) -> Result<(), ErrorType> {
    let ns = NameServer::new(root.unwrap()).await?;
    let root = ns.Get("blkdev".try_into().unwrap()).await?;
    let root = BlkDev::new(root.handle).await?;

    vfs::init(root, "fat32").await;

    let vfs = vfs::vfs();
    let server = Server::create()?;

    ns.Register("vfs".try_into().unwrap(), &server.connect_handle()?)
        .await
        .expect("Failed to register handle in nameserver");

    Vfs::for_each(server, move |req| {
        let vfs = vfs.clone();

        async move {
            match req {
                VfsRequest::Root(_) => {
                    let (disp, handle) = vfs.root().await?;

                    println!("Open root");
                    rokio::executor::spawn(disp);
                    Ok(VfsResponse::Root(RootRx { handle }))
                }
            }
        }
    })
    .await
}

include!(concat!(env!("OUT_DIR"), "/nameserver.rs"));
include!(concat!(env!("OUT_DIR"), "/blkdev.rs"));
include!(concat!(env!("OUT_DIR"), "/vfs.rs"));
