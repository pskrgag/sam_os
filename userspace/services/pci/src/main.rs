#![no_std]
#![no_main]

use alloc::sync::Arc;
use bindings_NameServer::NameServer;
use bindings_Pci::{FindRx, OpenRx, Pci, PciAddress as PciAddressRidl, PciRequest, PciResponse};
use device::PciDevice;
use fdt::Fdt;
use hal::address::VirtualAddress;
use libc::{handle::Handle, syscalls::Syscall};
use pci_types::PciAddress;
use rokio::server::Server;
use rtl::locking::spinlock::Spinlock;

mod device;
mod ecam;

#[rokio::main]
async fn main(nameserver: Option<Handle>) {
    let fdt = Syscall::get_fdt().unwrap();
    let fdt = unsafe { Fdt::from_ptr(fdt.to_raw::<u8>()).unwrap() };
    let ecam = Arc::new(Spinlock::new(ecam::PciEcam::new(&fdt).unwrap()));
    let server = Server::create().unwrap();

    let ns = NameServer::new(nameserver.unwrap()).await.unwrap();

    ns.Register("pci".into(), &server.connect_handle().unwrap())
        .await
        .expect("Failed to register PCI handle");

    Pci::for_each(server, move |req| {
        let ecam = ecam.clone();

        async move {
            match req {
                PciRequest::Open(value) => {
                    let address = PciAddress::new(
                        value.address.segment,
                        value.address.bus,
                        value.address.device,
                        value.address.function,
                    );
                    let (disp, handle) = PciDevice::new(address, ecam.clone())?;

                    rokio::executor::spawn(disp);
                    Ok(PciResponse::Open(OpenRx { device: handle }))
                }
                PciRequest::Find(value) => {
                    let ecam = ecam.lock();
                    let iter =
                        ecam.list_bfds(value.id.vendor, value.id.device)
                            .map(|x| PciAddressRidl {
                                segment: x.segment(),
                                bus: x.bus(),
                                device: x.device(),
                                function: x.function(),
                            });

                    Ok(PciResponse::Find(FindRx {
                        addresses: iter.collect(),
                    }))
                }
            }
        }
    })
    .await
    .unwrap()
}

include!(concat!(env!("OUT_DIR"), "/nameserver.rs"));
include!(concat!(env!("OUT_DIR"), "/pci.rs"));
