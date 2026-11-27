#![no_std]
#![no_main]
#![allow(unexpected_cfgs)]

use bindings_NameServer::NameServer;
use bindings_Pci::{Device, DeviceId, Pci};
use hal::{address::MemRange, arch::PAGE_SIZE};
use libc::{handle::Handle, vmm::vms::vms};

mod cards;
mod regs;
mod sdhci;
mod server;

#[rokio::main]
async fn main(nameserver: Option<Handle>) {
    let ns = NameServer::new(nameserver.unwrap()).await.unwrap();
    let pci = ns.Get("pci".into()).await.unwrap();
    let pci = Pci::new(pci.handle).await.unwrap();

    // These IDS are from QEMU
    let bfds = pci
        .Find(DeviceId {
            vendor: 0x1b36,
            device: 0x7,
        })
        .await
        .unwrap();

    let address = bfds.addresses.into_iter().next().unwrap();
    let pci_handle = Device::new(pci.Open(address).await.unwrap().device)
        .await
        .unwrap();

    let res = pci_handle.Map().await.unwrap();
    assert_eq!(res.data.len(), 1);

    let va = vms()
        .map_phys(MemRange::new(
            (res.data[0].base as usize).into(),
            (res.data[0].size as usize).next_multiple_of(PAGE_SIZE),
        ))
        .unwrap();
    let sdhci = sdhci::probe(va).unwrap();
    println!("SDHCI version {:?}", sdhci.version());

    server::start_server(sdhci, ns).await.unwrap();
}

include!(concat!(env!("OUT_DIR"), "/nameserver.rs"));
include!(concat!(env!("OUT_DIR"), "/pci.rs"));
include!(concat!(env!("OUT_DIR"), "/blkdev.rs"));
