#![no_std]
#![no_main]

use bindings_Display::{Display, DisplayInfo, DisplayRequest, DisplayResponse, GetFramebufferRx};
use bindings_NameServer::NameServer;
use fdt::Fdt;
use hal::address::VirtualAddress;
use libc::handle::Handle;
use libc::syscalls::Syscall;
use rokio::server::Server;
use rtl::error::ErrorType;

mod ramfb;

#[rokio::main]
async fn main(nameserver: Option<Handle>) {
    let ns = NameServer::new(nameserver.unwrap()).await.unwrap();
    start_server(ns).await.expect("Failed to start RAMFB");
}

async fn start_server(ns: NameServer) -> Result<(), ErrorType> {
    let fdt = Syscall::get_fdt()?;
    let fdt = unsafe { Fdt::from_ptr(fdt.to_raw::<u8>()).unwrap() };
    let ramfb = ramfb::RamFb::probe(&fdt)?;
    let server = Server::create()?;

    ns.Register("display".into(), &server.connect_handle()?)
        .await?;
    println!("Display ready ({}x{})", ramfb::WIDTH, ramfb::HEIGHT);

    Display::for_each(server, move |req| {
        let vmo = ramfb.framebuffer.handle().clone_handle();

        async move {
            match req {
                DisplayRequest::GetFramebuffer(_) => {
                    Ok(DisplayResponse::GetFramebuffer(GetFramebufferRx {
                        vmo: vmo?,
                        info: DisplayInfo {
                            width: ramfb::WIDTH,
                            heigth: ramfb::HEIGHT,
                        },
                    }))
                }
            }
        }
    })
    .await
}

include!(concat!(env!("OUT_DIR"), "/nameserver.rs"));
include!(concat!(env!("OUT_DIR"), "/display.rs"));
