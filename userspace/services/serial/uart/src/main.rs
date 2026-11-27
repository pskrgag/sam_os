#![no_main]
#![no_std]

use alloc::sync::Arc;
use bindings_Serial::{GetByteRx, PutRx, Serial, SerialRequest, SerialResponse};
use fdt::Fdt;
use hal::address::VirtualAddress;
use libc::handle::Handle;
use libc::syscalls::Syscall;
use rokio::server::Server;
use rtl::locking::spinlock::Spinlock;

mod pl011;

#[rokio::main]
async fn main(nameserver: Option<Handle>) {
    let fdt = Syscall::get_fdt().unwrap();
    let fdt = unsafe { Fdt::from_ptr(fdt.to_raw::<u8>()).unwrap() };

    let pl011 = Arc::new(Spinlock::new(pl011::probe(&fdt).unwrap()));
    let server = Server::create().unwrap();

    let nameserver = bindings_NameServer::NameServer::new(nameserver.unwrap())
        .await
        .unwrap();

    nameserver
        .Register(
            "serial".try_into().unwrap(),
            &server.connect_handle().unwrap(),
        )
        .await
        .expect("Failed to register handle in nameserver");

    println!("Starting 'uart' server...");

    Serial::for_each(server, move |req| {
        let pl011 = pl011.clone();

        async move {
            match req {
                SerialRequest::Put(value) => {
                    let mut pl011 = pl011.lock();

                    for bt in value.message.bytes() {
                        pl011.write_byte(bt);
                    }

                    Ok(SerialResponse::Put(PutRx {}))
                }
                SerialRequest::GetByte(_) => {
                    let byte = pl011.lock().read_byte();

                    Ok(SerialResponse::GetByte(GetByteRx { byte }))
                }
            }
        }
    })
    .await
    .unwrap();
}

include!(concat!(env!("OUT_DIR"), "/serial.rs"));
include!(concat!(env!("OUT_DIR"), "/nameserver.rs"));
