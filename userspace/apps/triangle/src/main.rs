#![no_std]
#![no_main]

use alloc::string::ToString;
use bindings_Display::Display;
use bindings_NameServer::NameServer;
use libc::handle::Handle;
use libc::vmm::vm_object::VmObject;
use libc::vmm::vms::vms;
use rtl::error::ErrorType;
use rtl::vmm::MappingType;

const WHITE: u32 = 0x00FFFFFF;
const RED: u32 = 0x00FF0000;

#[rokio::main]
async fn main(ns: Option<Handle>) -> Result<(), ErrorType> {
    let ns = NameServer::new(ns.unwrap()).await.unwrap();
    let display = ns.Get("display".to_string()).await?;
    let display = Display::new(display.handle).await?;

    let res = display.GetFramebuffer().await?;
    let fb = unsafe { VmObject::new(res.vmo) };
    let info = res.info;

    let mut map = vms().map_vm_object(&fb, None, MappingType::Data)?;
    let fb_data = unsafe { map.as_slice_mut::<u32>(info.width * info.heigth) };

    let (center_x, center_y) = (info.heigth / 2, info.width / 2);
    let radius = info.heigth / 4;

    for i in 0..info.heigth {
        for j in 0..info.width {
            let dx = i.wrapping_sub(center_x);
            let dy = j.wrapping_sub(center_y);

            if dx.wrapping_mul(dx) + dy.wrapping_mul(dy) < radius.pow(2) {
                fb_data[i * info.width + j] = RED;
            } else {
                fb_data[i * info.width + j] = WHITE;
            }
        }
    }

    println!("Hello, triangle!");
    Ok(())
}

include!(concat!(env!("OUT_DIR"), "/display.rs"));
include!(concat!(env!("OUT_DIR"), "/nameserver.rs"));
