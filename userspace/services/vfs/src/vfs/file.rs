use crate::bindings_Vfs::{File, FileRequest, FileResponse, ReadRx, WriteRx};
use crate::vfs::inode::{FileOperations, Inode, InodeKind};
use alloc::sync::Arc;
use alloc::vec::Vec;
use hal::address::VirtualAddress;
use libc::handle::Handle;
use libc::vmm::vm_object::VmObject;
use libc::vmm::vms::vms;
use rokio::mutex::Mutex;
use rokio::server::Server;
use rtl::error::ErrorType;
use rtl::vmm::MappingType;

pub struct OpenFile {
    offset: usize,
    ops: Arc<dyn FileOperations>,
}

impl OpenFile {
    pub fn new(
        inode: Arc<Inode>,
    ) -> Result<(impl Future<Output = Result<(), ErrorType>>, Handle), ErrorType> {
        let server = Server::create()?;

        let ops = match inode.kind() {
            InodeKind::File(dir) => dir.clone(),
            _ => return Err(ErrorType::InvalidArgument),
        };

        let raw_handle = server.connect_handle()?;
        let file = Arc::new(Mutex::new(Self { ops, offset: 0 }));

        Ok((
            File::for_each(server, move |req| {
                let file = file.clone();

                async move {
                    match req {
                        FileRequest::Read(value) => {
                            let vmo = unsafe { VmObject::new(value.vmo) };
                            let size = vmo.size()?;
                            let mut data = Self::buffer(value.size, size)?;
                            let mut file = file.lock().await?;
                            let read = file.ops.read(&mut data, file.offset).await?;

                            if read > data.len() {
                                return Err(ErrorType::InvalidArgument);
                            }

                            file.offset += read;
                            if read != 0 {
                                let buf = vms().map_vm_object(&vmo, None, MappingType::Data)?;
                                let address = buf.to_raw::<u8>() as *mut u8;

                                for (index, byte) in data[..read].iter().enumerate() {
                                    unsafe { address.add(index).write_volatile(*byte) };
                                }

                                vms().vm_free(address, size)?;
                            }

                            Ok(FileResponse::Read(ReadRx { read }))
                        }
                        FileRequest::Write(value) => {
                            let vmo = unsafe { VmObject::new(value.vmo) };
                            let size = vmo.size()?;
                            let mut data = Self::buffer(value.size, size)?;

                            if !data.is_empty() {
                                let buf = vms().map_vm_object(&vmo, None, MappingType::RoData)?;
                                let address = buf.to_raw::<u8>() as *mut u8;

                                for (index, byte) in data.iter_mut().enumerate() {
                                    *byte = unsafe { address.add(index).read_volatile() };
                                }

                                vms().vm_free(address, size)?;
                            }

                            let mut file = file.lock().await?;
                            let write = file.ops.write(&data, file.offset).await?;

                            if write > data.len() {
                                return Err(ErrorType::InvalidArgument);
                            }

                            file.offset += write;
                            Ok(FileResponse::Write(WriteRx { write }))
                        }
                    }
                }
            }),
            raw_handle,
        ))
    }

    fn buffer(size: usize, vmo_size: usize) -> Result<Vec<u8>, ErrorType> {
        if size > vmo_size {
            return Err(ErrorType::BufferTooSmall);
        }

        let mut data = Vec::new();

        data.try_reserve_exact(size)
            .map_err(|_| ErrorType::NoMemory)?;
        data.resize(size, 0);
        Ok(data)
    }
}
