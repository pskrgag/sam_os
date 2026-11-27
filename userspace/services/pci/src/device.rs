use super::ecam::{DeviceInfo, PciEcam};
use crate::bindings_Pci::{
    AllocateIrqRx, Device, DeviceRequest, DeviceResponse, MapRx, PciMapping,
};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::future::Future;
use hal::address::Address;
use libc::handle::Handle;
use pci_types::PciAddress;
use rokio::server::Server;
use rtl::error::ErrorType;
use rtl::locking::spinlock::Spinlock;

pub struct PciDevice {
    address: PciAddress,
    bus: Arc<Spinlock<PciEcam>>,
    info: DeviceInfo,
}

impl PciDevice {
    pub fn new(
        address: PciAddress,
        bus: Arc<Spinlock<PciEcam>>,
    ) -> Result<(impl Future<Output = Result<(), ErrorType>>, Handle), ErrorType> {
        let info = bus
            .lock()
            .device_info(address)
            .ok_or(ErrorType::InvalidArgument)?;
        let server = Server::create()?;
        let device = Arc::new(Spinlock::new(Self { address, bus, info }));
        let raw_handle = server.connect_handle()?;

        Ok((
            Device::for_each(server, move |req| {
                let device = device.clone();

                async move {
                    match req {
                        DeviceRequest::Map(_) => {
                            let device = device.lock();

                            let mappings: Vec<PciMapping> = device
                                .bus
                                .lock()
                                .mapping_address(device.address)
                                .unwrap()
                                .into_iter()
                                .map(|x| PciMapping {
                                    base: x.range.start().bits() as _,
                                    size: x.range.size() as _,
                                    index: x.index,
                                })
                                .collect();

                            Ok(DeviceResponse::Map(MapRx { data: mappings }))
                        }
                        DeviceRequest::AllocateIrq(_) => {
                            let device = device.lock();
                            let irq = device.bus.lock().allocate_irq(device.address)?;

                            Ok(DeviceResponse::AllocateIrq(AllocateIrqRx {
                                irq: irq.handle().clone_handle()?,
                            }))
                        }
                    }
                }
            }),
            raw_handle,
        ))
    }
}
