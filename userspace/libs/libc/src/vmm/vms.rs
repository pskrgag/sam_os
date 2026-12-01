use crate::handle::Handle;
use crate::syscalls::Syscall;
use crate::vmm::mapping::Mapping;
use crate::vmm::vm_object::VmObject;
use hal::address::*;
use rtl::error::ErrorType;
use rtl::vmm::MappingType;

pub static mut SELF_VMS: Option<Vms> = None;

pub struct Vms {
    h: Handle,
}

impl Vms {
    pub const fn new(h: Handle) -> Self {
        Self { h }
    }

    pub fn vm_allocate(&self, size: usize, mt: MappingType) -> Result<*mut u8, ErrorType> {
        Syscall::vm_allocate(&self.h, size, mt)
    }

    pub fn vm_free(&self, addr: *mut u8, size: usize) -> Result<(), ErrorType> {
        Syscall::vm_free(&self.h, addr, size)
    }

    pub fn map_vm_object(
        &self,
        o: &VmObject,
        to: Option<VirtAddr>,
        tp: MappingType,
    ) -> Result<Mapping<'_>, ErrorType> {
        let size = o.size()?;
        let address = Syscall::vm_map_vmo(
            &self.h,
            o.handle(),
            to.unwrap_or(VirtAddr::from_bits(0)),
            tp,
        )?;

        Ok(Mapping::new(self, address, size))
    }

    pub fn map_phys(&self, p: MemRange<PhysAddr>) -> Result<VirtAddr, ErrorType> {
        Syscall::vm_map_phys(&self.h, p.start(), p.size()).map(VirtAddr::from)
    }
}

unsafe impl Send for Vms {}
unsafe impl Sync for Vms {}

pub fn init_self_vms(h: Handle) {
    unsafe {
        SELF_VMS = Some(Vms::new(h));
    }
}

#[allow(static_mut_refs)]
pub fn vms() -> &'static Vms {
    unsafe { SELF_VMS.as_ref().unwrap() }
}
