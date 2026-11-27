#![no_main]
#![no_std]

use alloc::string::ToString;
use alloc::sync::Arc;
use libc::{handle::Handle, task::Task};
use rokio::server::Server;
use rtl::error::ErrorType;

static CPIO: &[u8] = include_bytes!(env!("CPIO_PATH"));

mod handle_table;
mod roottask;

#[rokio::main]
async fn main(_: Option<Handle>) -> Result<(), ErrorType> {
    let table = Arc::new(handle_table::HandleTable::new());
    let server = Server::create().unwrap();
    let public = server.connect_handle().unwrap();

    for i in cpio_reader::iter_files(CPIO) {
        let elf = i.file();
        let name = if let Some(pos) = i.name().rfind('/') {
            &i.name()[pos + 1..]
        } else {
            i.name()
        };

        let mut task = Task::create_from_elf(elf, name.to_string()).expect("Failed to create task");

        task.start(&public).unwrap();
        println!("Spawned '{}'", task.name());

        // Don't drop the last reference, since it will close a task
        core::mem::forget(task);
    }

    roottask::start(server, table).await?;
    Ok(())
}
