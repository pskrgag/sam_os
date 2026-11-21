#![no_std]
#![feature(variant_count)]

extern crate static_assertions;

pub mod error;
pub mod irq;
pub mod handle;
pub mod ipc;
pub mod locking;
pub mod misc;
pub mod signal;
pub mod syscalls;
pub mod vmm;
