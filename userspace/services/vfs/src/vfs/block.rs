//! Block device abstraction

use crate::BlkDev;
use libc::vmm::vm_object::VmObject;
use rtl::error::ErrorType;

/// Wrapper for block device
pub struct BlockDevice {
    dev: BlkDev,
    block_size: usize,
    block_count: usize,
}

impl BlockDevice {
    pub async fn new(dev: BlkDev) -> Result<Self, ErrorType> {
        let info = dev.GetInfo().await?;

        Ok(Self {
            dev,
            block_size: info.info.blockSize as _,
            block_count: info.info.blockCount,
        })
    }

    pub fn block_size(&self) -> usize {
        self.block_size
    }

    /// Reads one sector of data from the backing block device
    pub async fn set_block_size(&mut self, block_size: u16) -> Result<(), ErrorType> {
        self.dev.SetBlockSize(block_size).await?;
        self.block_size = block_size as _;
        Ok(())
    }

    /// Reads one sector of data from the backing block to VMO
    pub async fn read_sector_vmo(
        &self,
        block: u32,
        vmo: &VmObject,
        offset: usize,
    ) -> Result<(), ErrorType> {
        if block as usize > self.block_count {
            return Err(ErrorType::InvalidArgument);
        }

        self.dev.ReadBlock(block, vmo.handle(), offset).await?;
        Ok(())
    }

    /// Write one sector of data to the backing block from VMO
    pub async fn write_sector_vmo(
        &self,
        block: u32,
        vmo: &VmObject,
        offset: usize,
    ) -> Result<(), ErrorType> {
        if block as usize > self.block_count {
            return Err(ErrorType::InvalidArgument);
        }

        self.dev.WriteBlock(block, vmo.handle(), offset).await?;
        Ok(())
    }
}
