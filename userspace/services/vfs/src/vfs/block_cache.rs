//! Stupid block cache

use super::block::BlockDevice;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicUsize, Ordering};
use hal::arch::PAGE_SIZE;
use hashbrown::hash_map::HashMap;
use hashbrown::hash_set::HashSet;
use libc::vmm::mapping::Mapping;
use libc::vmm::vm_object::VmObject;
use rokio::condvar::Condvar;
use rokio::mutex::{Mutex, MutexGuard};
use rtl::error::ErrorType;
use scopeguard::guard;

const MIN_BLOCK: usize = 512;
const MAX_BLOCK: usize = PAGE_SIZE;

struct Vmo {
    vmo: VmObject,
    mapping: Mapping<'static>, // here we lie a bit, since mapping lt is bounded to Self::vmo
    users: AtomicUsize,
}

impl Vmo {
    pub fn new() -> Result<Arc<Self>, ErrorType> {
        let vmo =
            libc::factory::factory().create_vm_object(PAGE_SIZE, rtl::vmm::MappingType::Data)?;
        let mapping =
            libc::vmm::vms::vms().map_vm_object(&vmo, None, rtl::vmm::MappingType::Data)?;

        Ok(Arc::new(Self {
            vmo,
            mapping,
            users: 0.into(),
        }))
    }
}

impl Vmo {
    fn inc_users(&self) {
        self.users.fetch_add(1, Ordering::Acquire);
    }

    fn dec_users(&self) {
        self.users.fetch_sub(1, Ordering::Acquire);
    }
}

struct BlockCacheInner {
    map: HashMap<u32, Arc<Vmo>>,
    in_flight: HashSet<u32>,
}

pub struct BlockView {
    cache: Arc<BlockCache>,
    block: u32,
    vmo: Arc<Vmo>,
    vmo_offset: usize,
    block_size: usize,
}

impl BlockView {
    fn byte_offset(&self) -> usize {
        self.vmo_offset * self.block_size
    }

    pub fn as_slice(&self) -> &[u8] {
        unsafe {
            self.vmo
                .mapping
                .as_slice_at_offset(self.block_size, self.byte_offset())
        }
    }

    pub fn as_slice_mut(&mut self) -> &mut [u8] {
        unsafe {
            self.vmo
                .mapping
                .as_slice_mut_at_offset(self.block_size, self.byte_offset())
        }
    }

    pub async fn sync(&self) -> Result<(), ErrorType> {
        self.cache.sync_block(self).await
    }
}

impl Drop for BlockView {
    fn drop(&mut self) {
        self.vmo.dec_users();
    }
}

pub struct BlockCache {
    blk: BlockDevice,
    cv: Condvar,
    inner: Mutex<BlockCacheInner>,
}

impl BlockCache {
    pub fn new(blk: BlockDevice) -> Arc<Self> {
        assert!(blk.block_size() >= MIN_BLOCK && blk.block_size() <= MAX_BLOCK);

        Arc::new(Self {
            inner: Mutex::new(BlockCacheInner {
                map: HashMap::new(),
                in_flight: HashSet::new(),
            }),
            cv: Condvar::new(),
            blk,
        })
    }

    async fn sync_block(&self, block: &BlockView) -> Result<(), ErrorType> {
        self.blk
            .write_sector_vmo(block.block, &block.vmo.vmo, block.byte_offset())
            .await
    }

    fn blocks_in_vmo(&self) -> u32 {
        (PAGE_SIZE / self.blk.block_size()) as _
    }

    fn find_in_cache(
        self: &Arc<Self>,
        inner: &mut BlockCacheInner,
        block: u32,
    ) -> Option<BlockView> {
        let floor = block / self.blocks_in_vmo();
        let offset = block % self.blocks_in_vmo();

        if let Some(vmo) = inner.map.get(&floor) {
            vmo.inc_users();

            Some(BlockView {
                vmo: vmo.clone(),
                cache: self.clone(),
                block: block,
                block_size: self.blk.block_size(),
                vmo_offset: offset as _,
            })
        } else {
            None
        }
    }

    async fn wait_for_block<'a>(
        self: &Arc<Self>,
        mut inner: MutexGuard<'a, BlockCacheInner>,
        block: u32,
    ) -> Result<(Option<BlockView>, MutexGuard<'a, BlockCacheInner>), ErrorType> {
        if inner.in_flight.contains(&block) {
            inner = self
                .cv
                .wait(inner, |inner| !inner.in_flight.contains(&block))
                .await?;

            Ok((self.find_in_cache(&mut *inner, block), inner))
        } else {
            Ok((None, inner))
        }
    }

    pub async fn get_block(self: &Arc<Self>, block: u32) -> Result<BlockView, ErrorType> {
        let mut inner = self.inner.lock().await?;

        if let Some(block) = self.find_in_cache(&mut *inner, block) {
            Ok(block)
        } else {
            let (read_block, mut inner) = self.wait_for_block(inner, block).await?;

            if let Some(read_block) = read_block {
                return Ok(read_block);
            }

            let floor = block / self.blocks_in_vmo();
            let vmo = Vmo::new()?;

            inner.in_flight.insert(floor);

            let mut cleanup = guard(inner, |mut inner| {
                inner.in_flight.remove(&floor);
            });

            for i in 0..self.blocks_in_vmo() as usize {
                self.blk
                    .read_sector_vmo(
                        floor * self.blocks_in_vmo() + i as u32,
                        &vmo.vmo,
                        i * self.blk.block_size(),
                    )
                    .await?;
            }

            cleanup.map.insert(floor, vmo);
            self.cv.notify_all();
            Ok(self.find_in_cache(&mut *cleanup, block).unwrap())
        }
    }
}
