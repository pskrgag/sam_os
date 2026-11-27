//! File wrapper

use crate::bindings_Vfs::File as BindingFile;
use alloc::vec::Vec;
use hal::address::VirtualAddress;
use libc::factory::factory;
use libc::handle::Handle;
use libc::vmm::vms::vms;
use rtl::error::ErrorType;
use rtl::vmm::MappingType;

pub struct File {
    file: BindingFile,
}

impl File {
    const READ_CHUNK_SIZE: usize = 1 << 12;

    pub(crate) async unsafe fn new(h: Handle) -> Result<Self, ErrorType> {
        Ok(Self {
            file: BindingFile::new(h).await?,
        })
    }

    pub async fn read(&self, data: &mut [u8]) -> Result<usize, ErrorType> {
        if data.is_empty() {
            return Ok(0);
        }

        let vmo = factory().create_vm_object(data.len(), MappingType::Data)?;
        let size = vmo.size()?;
        let read_len = self.file.Read(data.len(), vmo.handle()).await?.read;

        if read_len > data.len() {
            return Err(ErrorType::InvalidArgument);
        }

        let buf = vms().map_vm_object(&vmo, None, MappingType::Data)?;
        let address = buf.to_raw::<u8>() as *mut u8;

        for (index, byte) in data[..read_len].iter_mut().enumerate() {
            *byte = unsafe { address.add(index).read_volatile() };
        }

        vms().vm_free(address, size)?;
        Ok(read_len)
    }

    pub async fn read_to_end(&self) -> Result<Vec<u8>, ErrorType> {
        let mut result = Vec::new();
        let mut chunk = [0; Self::READ_CHUNK_SIZE];

        loop {
            let read = self.read(&mut chunk).await?;
            result.extend_from_slice(&chunk[..read]);

            if read < chunk.len() {
                return Ok(result);
            }
        }
    }

    pub async fn write(&self, data: &[u8]) -> Result<usize, ErrorType> {
        if data.is_empty() {
            return Ok(0);
        }

        let vmo = factory().create_vm_object(data.len(), MappingType::Data)?;
        let size = vmo.size()?;
        let buf = vms().map_vm_object(&vmo, None, MappingType::Data)?;
        let address = buf.to_raw::<u8>() as *mut u8;

        for (index, byte) in data.iter().enumerate() {
            unsafe { address.add(index).write_volatile(*byte) };
        }

        vms().vm_free(address, size)?;
        let write_len = self.file.Write(data.len(), vmo.handle()).await?.write;

        if write_len > data.len() {
            return Err(ErrorType::InvalidArgument);
        }

        Ok(write_len)
    }
}
