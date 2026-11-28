use crate::mm::pmm::page_list::PageList;

use super::vmo::VmObject;
use adt::{Avl, AvlNode, Cursor};
use alloc::sync::Arc;
use core::cmp::Ordering;
use hal::address::*;
use rtl::error::ErrorType;
use rtl::vmm::MappingType;

#[derive(Debug, Clone)]
struct NodeState {
    min_byte: VirtAddr,
    max_byte: VirtAddr,
    max_gap: usize,
}

pub enum VmaState {
    Anonymous { list: PageList },
    Vmo { object: Arc<VmObject> },
    Mmio { range: MemRange<PhysAddr> },
    Reserved,
}

pub enum VmaStateInner {
    Valid(VmaState),
    Invalid,
}

struct Vma {
    range: MemRange<VirtAddr>,
    prot: MappingType,
    state: VmaStateInner,
    stats: NodeState,
}

pub struct VmaReservation<'a> {
    range: MemRange<VirtAddr>,
    list: &'a mut VmaList,
}

impl core::fmt::Debug for Vma {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "Range {:?}, MaxGap: {:x} Max Byte: {:x}",
            self.range, self.stats.max_gap, self.stats.max_byte
        )
    }
}

impl AvlNode for Vma {
    unsafe fn update_node(&mut self, left: Option<&Vma>, right: Option<&Vma>) {
        let left_gap = if let Some(left) = left {
            let gap_left = self.first_occupied_byte().bits() - left.max_byte().bits() - 1;

            self.stats.min_byte = left.stats.min_byte;
            gap_left.max(left.max_gap())
        } else {
            self.stats.min_byte = self.first_occupied_byte();
            0
        };

        let right_gap = if let Some(right) = right {
            let gap_right = right.min_byte() - self.last_occupied_byte() - 1;

            self.stats.max_byte = right.stats.max_byte;
            gap_right.max(right.max_gap())
        } else {
            self.stats.max_byte = self.last_occupied_byte();
            0
        };

        self.stats.max_gap = left_gap.max(right_gap);
    }
}

impl VmaReservation<'_> {
    pub fn commit(self, mt: MappingType, state: VmaState) -> Result<VirtAddr, ErrorType> {
        self.list.new_vma_raw(self.range, mt, state)
    }

    pub fn range(&self) -> MemRange<VirtAddr> {
        self.range
    }
}

impl Vma {
    pub fn new(range: MemRange<VirtAddr>, prot: MappingType, state: VmaState) -> Self {
        Self {
            range,
            stats: NodeState {
                min_byte: range.start,
                max_byte: range.last(),
                max_gap: 0,
            },
            prot,
            state: VmaStateInner::Valid(state),
        }
    }

    pub fn min_byte(&self) -> VirtAddr {
        self.stats.min_byte
    }

    pub fn max_byte(&self) -> VirtAddr {
        self.stats.max_byte
    }

    pub fn max_gap(&self) -> usize {
        self.stats.max_gap
    }

    pub fn first_occupied_byte(&self) -> VirtAddr {
        self.range.start
    }

    pub fn last_occupied_byte(&self) -> VirtAddr {
        (self.range.start + self.range.size - 1).into()
    }
}

pub struct VmaList {
    tree: Avl<Vma>,
    start: usize,
    size: usize,
}

impl VmaList {
    pub fn new_user() -> Self {
        let range = super::layout::vmm_range(loader_protocol::VmmLayoutKind::User);

        Self {
            tree: Avl::new(),
            start: range.start.into(),
            size: range.size(),
        }
    }

    pub fn new_kernel() -> Self {
        let range = super::layout::vmm_range(loader_protocol::VmmLayoutKind::VmAlloc);

        Self {
            tree: Avl::new(),
            start: range.start.into(),
            size: range.size,
        }
    }

    fn gap_left(&self, vma: &Cursor<Vma>) -> usize {
        let left = vma.left();

        if let Some(left) = left {
            vma.current().unwrap().first_occupied_byte() - left.max_byte() + 1
        } else {
            0
        }
    }

    fn gap_right(&self, vma: &Cursor<Vma>) -> usize {
        let right = vma.right();

        if let Some(right) = right {
            right.min_byte() - vma.current().unwrap().last_occupied_byte() + 1
        } else {
            0
        }
    }

    fn find_free_space(&self, size: usize, base: Option<usize>) -> Result<VirtAddr, ErrorType> {
        if size > self.size {
            return Err(ErrorType::InvalidArgument);
        }

        if self.tree.is_empty() {
            // If tree is empty just take the address from the beginning.
            let start = base.unwrap_or(self.start);

            Ok(start.into())
        } else if let Some(base) = base {
            if base < self.start {
                return Err(ErrorType::InvalidArgument);
            }

            // Find the last VMA whose start is at or below the requested address.
            let mut cursor = self.tree.root();

            while let Some(vma) = cursor.current() {
                match vma.first_occupied_byte().bits().cmp(&base) {
                    Ordering::Less => {
                        if cursor.right().is_none() {
                            break;
                        }

                        cursor.move_right();
                    }
                    Ordering::Greater => {
                        if cursor.left().is_none() {
                            cursor.move_prev();
                            break;
                        }

                        cursor.move_left();
                    }
                    Ordering::Equal => break,
                }
            }

            // If a preceding VMA exists, check whether it contains the address.
            if let Some(vma) = cursor.current() {
                let right = cursor.right();

                if vma.range.contains_addr(base.into()) {
                    return Err(ErrorType::AlreadyExists);
                }

                let enough_space = if let Some(right) = right {
                    right.range.start - base.into() >= size
                } else {
                    self.start + self.size - base >= size
                };

                enough_space
                    .then_some(base.into())
                    .ok_or(ErrorType::NoMemory)
            } else {
                // If it does not exists, check the range from the start of the address space to
                // the base
                let cursor = self.tree.root();
                let root = cursor.current().expect("Root must exist here");

                (root.min_byte() - base.into() > size)
                    .then_some(base.into())
                    .ok_or(ErrorType::NoMemory)
            }
        } else {
            // User wants to find any free rang with size.
            let cursor = self.tree.root();
            let root = cursor.current().expect("Root must exist here");

            if root.max_gap() == 0 {
                // There is no gaps in current sub-tree. It's can be because of
                //
                // 1) Tree is full
                // 2) No gaps between allocated VMAs

                // Tree is full
                if root.max_byte().bits() == self.start + self.size - 1
                    && root.min_byte().bits() == self.start
                {
                    return Err(ErrorType::NoMemory);
                }

                if root.min_byte().bits() != self.start {
                    let gap = root.min_byte().bits() - self.start;

                    (gap >= size)
                        .then_some(self.start.into())
                        .ok_or(ErrorType::NoMemory)
                } else if root.max_byte().bits() != self.start + self.size - 1 {
                    let space_end = self.start + self.size - 1;
                    let gap = space_end - root.max_byte().bits();

                    (gap >= size)
                        .then_some((root.max_byte() + 1).into())
                        .ok_or(ErrorType::NoMemory)
                } else {
                    Err(ErrorType::NoMemory)
                }
            } else {
                let can_insert_here = |cursor: &Cursor<Vma>, size: usize| -> Option<VirtAddr> {
                    if self.gap_left(cursor) >= size {
                        Some((cursor.left().unwrap().max_byte() + 1).into())
                    } else if self.gap_right(cursor) >= size {
                        Some((cursor.current().unwrap().last_occupied_byte() + 1).into())
                    } else {
                        None
                    }
                };

                let mut cursor = self.tree.root();

                while cursor.current().is_some() {
                    if let Some(start) = can_insert_here(&cursor, size) {
                        return Ok(start);
                    }

                    if cursor.left().is_none() && cursor.right().is_none() {
                        break;
                    }

                    if let Some(left) = cursor.left() && left.max_gap() >= size {
                        cursor.move_left();
                        continue;
                    }

                    if let Some(right) = cursor.right() && right.max_gap() >= size {
                        cursor.move_right();
                        continue;
                    }

                    break;
                }

                // We can only insert at the end or at the beginning here

                let root = cursor.current().unwrap();

                if root.min_byte().bits() - self.start >= size {
                    return Ok(self.start.into());
                }

                if self.start + self.size - root.max_byte().bits() > size {
                    return Ok((root.max_byte() + 1).into());
                }

                Err(ErrorType::NoMemory)
            }
        }
    }

    pub fn vma_protect(
        &mut self,
        range: MemRange<VirtAddr>,
        mt: MappingType,
    ) -> Result<(), ErrorType> {
        let mut cursor = self.tree.lower_bound_mut(&range.start());

        if let Some(vma) = cursor.current() && vma.range == range {
            vma.prot = mt;
            Ok(())
        } else {
            Err(ErrorType::NotFound)
        }
    }

    pub fn reserve_space<'a>(
        &'a mut self,
        size: usize,
        base: Option<usize>,
    ) -> Option<VmaReservation<'a>> {
        let start = self.find_free_space(size, base).ok()?;

        Some(VmaReservation {
            range: MemRange::new(start, size),
            list: self,
        })
    }

    fn new_vma_raw(
        &mut self,
        range: MemRange<VirtAddr>,
        mt: MappingType,
        state: VmaState,
    ) -> Result<VirtAddr, ErrorType> {
        debug_assert!(range.start().is_page_aligned());
        let vma = Vma::new(range, mt, state);
        let inserted = self.tree.insert(vma).map_err(|_| ErrorType::NoMemory)?;

        debug_assert!(inserted);
        Ok(range.start())
    }

    pub fn new_vma(
        &mut self,
        size: usize,
        base: Option<usize>,
        mt: MappingType,
        state: VmaState,
    ) -> Result<VirtAddr, ErrorType> {
        let start = self.find_free_space(size, base)?;
        self.new_vma_raw(MemRange::new(start, size), mt, state)
    }

    pub fn free<F: FnMut(VmaState, &MemRange<VirtAddr>)>(
        &mut self,
        range: MemRange<VirtAddr>,
        mut cb: F,
    ) -> Result<(), ErrorType> {
        if self.tree.size() == 0 {
            return Ok(());
        }

        let mut cursor = self.tree.lower_bound_mut(&range.start());
        if let Some(vma) = cursor.current() && vma.range == range {
            let VmaStateInner::Valid(state) =
                core::mem::replace(&mut vma.state, VmaStateInner::Invalid)
            else {
                panic!("Invalid state");
            };

            cb(state, &vma.range);
            Ok(())
        } else {
            Err(ErrorType::NotFound)
        }
    }
}

impl PartialEq for Vma {
    fn eq(&self, other: &Self) -> bool {
        self.range.eq(&other.range)
    }
}

impl PartialEq<VirtAddr> for Vma {
    fn eq(&self, other: &VirtAddr) -> bool {
        self.range.start() == *other
    }
}

impl PartialOrd for Vma {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialOrd<VirtAddr> for Vma {
    fn partial_cmp(&self, other: &VirtAddr) -> Option<Ordering> {
        Some(self.range.start().cmp(other))
    }
}

impl Ord for Vma {
    fn cmp(&self, other: &Self) -> Ordering {
        self.range.start().cmp(&other.range.start)
    }
}

impl Eq for Vma {}

#[cfg(test)]
mod test {
    use super::*;
    use crate::*;
    use test_macros::*;

    #[kernel_test]
    fn vma_list_add_fixed() {
        let mut list = VmaList::new_user();

        let new_vma = list
            .new_vma(0x1000, Some(0x20000), MappingType::None, VmaState::Reserved)
            .unwrap();

        test_assert_eq!(new_vma, VirtAddr::from_bits(0x20000));

        let new_vma = list
            .new_vma(0x1000, Some(0x30000), MappingType::None, VmaState::Reserved)
            .unwrap();
        test_assert_eq!(new_vma, VirtAddr::from_bits(0x30000));

        let new_vma = list.new_vma(0x1000, Some(0x1000), MappingType::None, VmaState::Reserved);
        test_assert!(new_vma.is_err());

        let new_vma = list.new_vma(0x1000, Some(0x0), MappingType::None, VmaState::Reserved);
        test_assert!(new_vma.is_err());
    }
}
