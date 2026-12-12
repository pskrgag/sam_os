//! Arch agnostic wrappers for DMA
#![no_std]

use core::marker::PhantomData;
use core::mem::size_of;
use hal::address::{MemRange, PhysAddr, VirtAddr, VirtualAddress};
use libc::factory::factory;
use libc::handle::Handle;
use libc::vmm::mapping::Mapping;
use libc::vmm::vm_object::VmObject;
use libc::vmm::vms::vms;
use rtl::error::ErrorType;
use rtl::vmm::MappingType;

pub struct DmaBuffer<T: Copy> {
    va: MemRange<VirtAddr>,
    pa: MemRange<PhysAddr>,
    _mapping: Mapping<'static>,
    vmo: VmObject,
    _pd: PhantomData<T>,
}

impl<T: Copy> DmaBuffer<T> {
    pub fn new(entries: usize) -> Result<Self, ErrorType> {
        Self::new_with_mapping(entries, MappingType::Device)
    }

    pub fn new_coherent(entries: usize) -> Result<Self, ErrorType> {
        Self::new_with_mapping(entries, MappingType::Data)
    }

    fn new_with_mapping(entries: usize, mt: MappingType) -> Result<Self, ErrorType> {
        let num_bytes = size_of::<T>() * entries;

        let vmo = factory().create_vm_object_contig(num_bytes, mt)?;
        let va = vms().map_vm_object(&vmo, None, mt)?;
        let pa = vmo.get_phys_info()?;

        Ok(Self {
            va: MemRange::new(va.addr(), num_bytes),
            pa: MemRange::new(pa, num_bytes),
            _mapping: va,
            vmo,
            _pd: PhantomData,
        })
    }

    pub fn handle(&self) -> &Handle {
        self.vmo.handle()
    }

    pub fn size(&self) -> usize {
        self.va.size()
    }

    pub fn pa(&self) -> PhysAddr {
        self.pa.start()
    }

    pub fn read(&mut self, idx: usize) -> T {
        assert!(idx < self.va.size() / size_of::<T>());

        // TODO: here we rely on kernel mapping VMO as uncached NeReGe memory. In future it would be
        // better to do cache maintance in the user-space
        unsafe {
            core::arch::asm!("dsb sy");
            self.va.start().to_raw_mut::<T>().add(idx).read_volatile()
        }
    }

    pub fn read_slice(&mut self, idx: usize, length: usize) -> &[T] {
        assert!(idx + length <= self.va.size() / size_of::<T>());

        unsafe {
            core::arch::asm!("dsb sy");
            core::slice::from_raw_parts(self.va.start().to_raw_mut::<T>().add(idx), length)
        }
    }

    pub fn write_slice(&mut self, offset: usize, data: &[T]) {
        assert!(offset + data.len() <= self.va.size() / size_of::<T>());

        unsafe {
            self.va
                .start()
                .to_raw_mut::<T>()
                .add(offset)
                .copy_from_nonoverlapping(data.as_ptr(), data.len() * size_of::<T>());

            core::arch::asm!("dsb sy");
        }
    }

    pub fn write(&mut self, idx: usize, val: T) {
        assert!(idx < self.va.size() / size_of::<T>());

        // TODO: here we rely on kernel mapping VMO as uncached NeReGe memory. In future it would be
        // better to do cache maintance in the user-space
        unsafe {
            self.va
                .start()
                .to_raw_mut::<T>()
                .add(idx)
                .write_volatile(val);

            core::arch::asm!("dsb sy");
        }
    }
}
