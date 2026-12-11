use super::Filesystem;
use crate::vfs::inode::Inode;
use alloc::sync::Arc;
use rtl::error::ErrorType;
use sb::SuperBlock;
use crate::vfs::block::BlockDevice;
use crate::vfs::block_cache::BlockCache;

mod dir;
mod fat;
mod fat_alloc;
mod file;
mod sb;

pub struct Fat32;

impl Filesystem for Fat32 {
    async fn try_mount(mut blk: BlockDevice) -> Result<Arc<Inode>, ErrorType> {
        blk.set_block_size(512).await?;

        let blk = BlockCache::new(blk);

        let sb = Arc::new(SuperBlock::from_dev(blk).await?);

        Ok(sb.root())
    }
}
