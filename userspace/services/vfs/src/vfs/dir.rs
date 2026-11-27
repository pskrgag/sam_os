use crate::bindings_Vfs::{
    Directory, DirectoryRequest, DirectoryResponse, ListRx, OpenDirRx, OpenFileRx,
};
use crate::vfs::{CreateType, Dentry};
use alloc::sync::Arc;
use libc::handle::Handle;
use rokio::server::Server;
use rtl::error::ErrorType;

pub struct OpenDirectory {
    dentry: Arc<Dentry>,
}

impl OpenDirectory {
    pub fn new(
        dentry: Arc<Dentry>,
    ) -> Result<(impl Future<Output = Result<(), ErrorType>> + Send, Handle), ErrorType> {
        let server = Server::create()?;

        if !dentry.is_dir() {
            return Err(ErrorType::InvalidArgument);
        }

        let raw_handle = server.connect_handle()?;
        let dir = Arc::new(Self { dentry });

        Ok((
            Directory::for_each(server, move |req| {
                let dir = dir.clone();

                async move {
                    match req {
                        DirectoryRequest::List(_) => {
                            let res = dir.dentry.list().await?;
                            Ok(DirectoryResponse::List(ListRx { entries: res }))
                        }
                        DirectoryRequest::OpenFile(value) => {
                            let file = dir
                                .dentry
                                .lookup_or_create(
                                    &*value.name,
                                    value.create.then_some(CreateType::File),
                                )
                                .await?;

                            if !file.inode().is_file() {
                                return Err(ErrorType::InvalidArgument);
                            }

                            let (handler, handle) =
                                super::file::OpenFile::new(file.inode().clone())?;

                            rokio::executor::spawn(handler);
                            Ok(DirectoryResponse::OpenFile(OpenFileRx { handle }))
                        }
                        DirectoryRequest::OpenDir(value) => {
                            let new_dir = dir
                                .dentry
                                .lookup_or_create(
                                    &*value.name,
                                    value.create.then_some(CreateType::Directory),
                                )
                                .await?;

                            if !new_dir.inode().is_dir() {
                                return Err(ErrorType::InvalidArgument);
                            }

                            let (handler, handle) = OpenDirectory::new(new_dir)?;

                            rokio::executor::spawn(handler);
                            Ok(DirectoryResponse::OpenDir(OpenDirRx { handle }))
                        }
                    }
                }
            }),
            raw_handle,
        ))
    }
}
