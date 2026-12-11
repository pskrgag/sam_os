use super::vms::Vms;
use hal::address::{VirtAddr, VirtualAddress};

#[must_use]
pub struct Mapping<'a> {
    vms: &'a Vms,
    address: VirtAddr,
    size: usize,
}

impl<'a> Mapping<'a> {
    pub(super) fn new(vms: &'a Vms, address: VirtAddr, size: usize) -> Self {
        Self { vms, address, size }
    }

    pub fn addr(&self) -> VirtAddr {
        self.address
    }

    pub fn size(&self) -> usize {
        self.size
    }

    pub fn into_raw(self) -> VirtAddr {
        let address = self.address;

        core::mem::forget(self);
        address
    }

    /// # Safety
    /// The mapping must be in the current address space and contain `count` valid,
    /// aligned values of T. The caller must prevent conflicting accesses.
    pub unsafe fn as_slice<T>(&self, count: usize) -> &[T] {
        self.check_range::<T>(count, 0);

        unsafe { self.address.as_slice(count) }
    }

    /// # Safety
    /// The range at the byte offset must satisfy the requirements of as_slice.
    pub unsafe fn as_slice_at_offset<T>(&self, count: usize, offset: usize) -> &[T] {
        self.check_range::<T>(count, offset);

        unsafe {
            core::slice::from_raw_parts(self.address.to_raw::<u8>().add(offset).cast::<T>(), count)
        }
    }

    /// # Safety
    /// The range at the byte offset must satisfy the requirements of as_slice.
    pub unsafe fn as_slice_mut_at_offset<T>(&self, count: usize, offset: usize) -> &mut [T] {
        self.check_range::<T>(count, offset);

        unsafe {
            core::slice::from_raw_parts_mut(
                self.address.to_raw_mut::<u8>().add(offset).cast::<T>(),
                count,
            )
        }
    }

    /// # Safety
    /// The mapping must be writable in the current address space and contain
    /// `count` valid, aligned values of T. The caller must ensure exclusive access.
    pub unsafe fn as_slice_mut<T>(&mut self, count: usize) -> &mut [T] {
        self.check_range::<T>(count, 0);

        unsafe { self.address.as_slice_mut(count) }
    }

    /// # Safety
    /// The range at the byte offset must satisfy the requirements of as_slice_mut.
    pub unsafe fn as_slice_at_offset_mut<T>(&mut self, count: usize, offset: usize) -> &mut [T] {
        self.check_range::<T>(count, offset);

        unsafe { self.address.as_slice_at_offset_mut(count, offset) }
    }

    fn check_range<T>(&self, count: usize, offset: usize) {
        assert!(offset <= self.size);
        assert!(count <= isize::MAX as usize / core::mem::size_of::<T>().max(1));
        assert!(count * core::mem::size_of::<T>() <= self.size - offset);
    }
}

impl Drop for Mapping<'_> {
    fn drop(&mut self) {
        self.vms
            .vm_free(self.address.to_raw_mut(), self.size)
            .unwrap();
    }
}
