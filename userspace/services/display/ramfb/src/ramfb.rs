use core::ptr::NonNull;
use dma::DmaBuffer;
use fdt::Fdt;
use hal::address::{Address, MemRange, PhysAddr, VirtualAddress};
use hal::arch::PAGE_SIZE;
use libc::vmm::vms::vms;
use rtl::error::ErrorType;
use safe_mmio::{
    UniqueMmioPointer, field,
    fields::{ReadOnly, WriteOnly},
};

pub const WIDTH: usize = 1280;
pub const HEIGHT: usize = 720;
const STRIDE: usize = WIDTH * 4;
const XRGB8888: u32 = u32::from_le_bytes(*b"XR24");

const QEMU_CFG_FILE_DIR: u16 = 0x19;
const QEMU_CFG_DMA_CTL_ERROR: u32 = 0x01;
const QEMU_CFG_DMA_CTL_SELECT: u32 = 0x08;
const QEMU_CFG_DMA_CTL_WRITE: u32 = 0x10;

#[repr(C)]
struct FwCfgRegs {
    data: ReadOnly<u8>,
    _reserved0: [u8; 7],
    selector: WriteOnly<u16>,
    _reserved1: [u8; 6],
    dma: u64,
}

#[derive(Clone, Copy)]
#[repr(C)]
struct DmaAccess {
    control: u32,
    length: u32,
    address: u64,
}

#[repr(C, packed)]
#[derive(Clone, Copy)]
struct RamFbConfig {
    addr: u64,
    fourcc: u32,
    flags: u32,
    width: u32,
    height: u32,
    stride: u32,
}

struct FwCfg {
    regs: UniqueMmioPointer<'static, FwCfgRegs>,
}

impl FwCfg {
    fn read<const N: usize>(&mut self) -> [u8; N] {
        core::array::from_fn(|_| field!(self.regs, data).read())
    }

    fn find_ramfb(&mut self) -> Option<u16> {
        field!(self.regs, selector).write(QEMU_CFG_FILE_DIR.to_be());
        let count = u32::from_be_bytes(self.read());

        for _ in 0..count {
            let size = u32::from_be_bytes(self.read());
            let selector = u16::from_be_bytes(self.read());
            let _reserved = self.read::<2>();
            let name = self.read::<56>();

            if name.starts_with(b"etc/ramfb\0") && size as usize == size_of::<RamFbConfig>() {
                return Some(selector);
            }
        }

        None
    }
}

pub struct RamFb {
    pub framebuffer: DmaBuffer<u32>,
}

impl RamFb {
    pub fn probe(fdt: &Fdt) -> Result<Self, ErrorType> {
        let node = fdt
            .find_compatible(&["qemu,fw-cfg-mmio"])
            .ok_or(ErrorType::NotFound)?;
        let reg = node
            .reg()
            .and_then(|mut regs| regs.next())
            .ok_or(ErrorType::InvalidArgument)?;
        let size = reg.size.ok_or(ErrorType::InvalidArgument)?;

        if size < size_of::<FwCfgRegs>() {
            return Err(ErrorType::InvalidArgument);
        }

        let base = vms().map_phys(MemRange::new(
            PhysAddr::from_bits(reg.starting_address as usize),
            size.next_multiple_of(PAGE_SIZE),
        ))?;
        let base = NonNull::new(base.to_raw_mut()).ok_or(ErrorType::Fault)?;
        let mut fw_cfg = FwCfg {
            regs: unsafe { UniqueMmioPointer::new(base) },
        };
        let selector = fw_cfg.find_ramfb().ok_or(ErrorType::NotFound)?;
        let mut descriptor = DmaBuffer::new(1)?;
        let framebuffer = DmaBuffer::new_coherent(WIDTH * HEIGHT)?;
        let mut config = DmaBuffer::new(1)?;

        config.write(
            0,
            RamFbConfig {
                addr: (framebuffer.pa().bits() as u64).to_be(),
                fourcc: XRGB8888.to_be(),
                flags: 0,
                width: (WIDTH as u32).to_be(),
                height: (HEIGHT as u32).to_be(),
                stride: (STRIDE as u32).to_be(),
            },
        );

        let control = (selector as u32) << 16 | QEMU_CFG_DMA_CTL_SELECT | QEMU_CFG_DMA_CTL_WRITE;
        descriptor.write(
            0,
            DmaAccess {
                control: control.to_be(),
                length: (config.size() as u32).to_be(),
                address: (config.pa().bits() as u64).to_be(),
            },
        );

        unsafe {
            field!(fw_cfg.regs, dma).write_unsafe((descriptor.pa().bits() as u64).to_be());
        }

        loop {
            let control = u32::from_be(descriptor.read(0).control);
            if control == 0 {
                return Ok(Self { framebuffer });
            }
            if control & QEMU_CFG_DMA_CTL_ERROR != 0 {
                return Err(ErrorType::InternalError);
            }

            core::hint::spin_loop();
        }
    }
}
