use crate::vfs::inode::Inode;
use alloc::sync::Arc;
use rtl::error::ErrorType;
use crate::vfs::block::BlockDevice;

pub mod fat32;

pub trait Filesystem {
    /// Mounts device and return root directory inode
    async fn try_mount(blk: BlockDevice) -> Result<Arc<Inode>, ErrorType>;
}
