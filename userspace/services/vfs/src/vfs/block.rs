//! Block device abstraction

use crate::BlkDev;
use libc::factory::factory;
use libc::vmm::vms::vms;
use rtl::error::ErrorType;
use rtl::vmm::MappingType;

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

    /// Reads one sector of data from the backing block device
    pub async fn set_block_size(&mut self, block_size: u16) -> Result<(), ErrorType> {
        self.dev.SetBlockSize(block_size).await?;
        self.block_size = block_size as _;
        Ok(())
    }

    /// Reads one sector of data from the backing block device
    pub async fn read_sector(&self, block: u32, to: &mut [u8]) -> Result<(), ErrorType> {
        if block as usize > self.block_count {
            return Err(ErrorType::InvalidArgument);
        }

        let vmo = factory().create_vm_object_contig(self.block_size, MappingType::Data)?;
        let vmo_map = vms().map_vm_object(&vmo, None, MappingType::Data)?;

        self.dev.ReadBlock(block, vmo.handle(), 0).await?;

        unsafe {
            to.copy_from_slice(vmo_map.as_slice(self.block_size));
        }

        Ok(())
    }

    /// Writes one sector of data to the backing block device
    pub async fn write_sector(&self, block: u32, from: &[u8]) -> Result<(), ErrorType> {
        if block as usize > self.block_count {
            return Err(ErrorType::InvalidArgument);
        }

        let vmo = factory().create_vm_object_contig(self.block_size, MappingType::Data)?;
        let mut vmo_map = vms().map_vm_object(&vmo, None, MappingType::Data)?;
        let slice = unsafe { vmo_map.as_slice_mut(self.block_size) };

        slice.copy_from_slice(from);

        self.dev.WriteBlock(block, vmo.handle(), 0).await?;
        Ok(())
    }
}
