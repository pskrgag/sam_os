use super::bindings_NameServer::NameServer;
use crate::cards::Card;
use alloc::boxed::Box;
use alloc::sync::Arc;
use bindings_BlkDev::{
    BlkDev, BlkDevRequest, BlkDevResponse, BlockInfo, GetInfoRx, ReadBlockRx, SetBlockSizeRx,
    WriteBlockRx,
};
use hal::address::VirtualAddress;
use libc::vmm::{vm_object::VmObject, vms::vms};
use rokio::server::Server;
use rtl::error::ErrorType;
use rtl::locking::spinlock::Spinlock;
use rtl::vmm::MappingType;

pub async fn start_server(sdhci: Box<dyn Card>, ns: NameServer) -> Result<(), ErrorType> {
    let server = Server::create()?;
    let sdhci = Arc::new(Spinlock::new(sdhci));

    ns.Register("blkdev".try_into().unwrap(), &server.connect_handle()?)
        .await
        .expect("Failed to register handle in nameserver");

    BlkDev::for_each(server, move |req| {
        let sdhci = sdhci.clone();

        async move {
            match req {
                BlkDevRequest::ReadBlock(value) => {
                    let vmo = unsafe { VmObject::new(value.vmo) };
                    let size = vmo.size()?;
                    let mut card = sdhci.lock();
                    let block_size = card.block_size() as usize;

                    if size <= value.vmoOffset {
                        return Err(ErrorType::InvalidArgument);
                    }

                    if size - value.vmoOffset < block_size as _ {
                        return Err(ErrorType::InvalidArgument);
                    }

                    let mut map = vms().map_vm_object(&vmo, None, MappingType::Data)?;
                    let data = unsafe { map.as_slice_mut::<u8>(card.block_size() as _) };

                    card.read_block(
                        value.blockIdx,
                        &mut data[value.vmoOffset..value.vmoOffset + block_size],
                    )?;

                    Ok(BlkDevResponse::ReadBlock(ReadBlockRx {}))
                }
                BlkDevRequest::WriteBlock(value) => {
                    let vmo = unsafe { VmObject::new(value.vmo) };
                    let size = vmo.size()?;
                    let mut card = sdhci.lock();
                    let block_size = card.block_size() as usize;

                    if size <= value.vmoOffset {
                        return Err(ErrorType::InvalidArgument);
                    }

                    if size - value.vmoOffset < block_size as _ {
                        return Err(ErrorType::InvalidArgument);
                    }

                    let mut map = vms().map_vm_object(&vmo, None, MappingType::RoData)?;
                    let data = unsafe { map.as_slice_mut::<u8>(card.block_size() as _) };

                    card.write_block(
                        value.blockIdx,
                        &data[value.vmoOffset..value.vmoOffset + block_size],
                    )?;
                    Ok(BlkDevResponse::WriteBlock(WriteBlockRx {}))
                }
                BlkDevRequest::GetInfo(_) => {
                    let card = sdhci.lock();

                    Ok(BlkDevResponse::GetInfo(GetInfoRx {
                        info: BlockInfo {
                            blockSize: card.block_size(),
                            blockCount: card.device_size() / card.block_size() as usize,
                        },
                    }))
                }
                BlkDevRequest::SetBlockSize(value) => {
                    let mut card = sdhci.lock();

                    card.set_block_size(value.blockSize)?;
                    Ok(BlkDevResponse::SetBlockSize(SetBlockSizeRx {}))
                }
            }
        }
    })
    .await
}

include!(concat!(env!("OUT_DIR"), "/blkdev.rs"));
