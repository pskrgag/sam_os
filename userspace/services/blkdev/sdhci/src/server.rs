use super::bindings_NameServer::NameServer;
use crate::cards::Card;
use alloc::boxed::Box;
use alloc::sync::Arc;
use bindings_BlkDev::{
    BlkDev, BlkDevRequest, BlkDevResponse, BlockInfo, GetInfoRx, ReadBlockRx, SetBlockSizeRx,
    WriteBlockRx,
};
use rokio::server::Server;
use rtl::error::ErrorType;
use rtl::locking::spinlock::Spinlock;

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
                    let mut card = sdhci.lock();
                    let data = card.read_block(value.blockIdx)?;

                    Ok(BlkDevResponse::ReadBlock(ReadBlockRx { data }))
                }
                BlkDevRequest::WriteBlock(value) => {
                    let mut card = sdhci.lock();

                    card.write_block(value.blockIdx, &value.data)?;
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
