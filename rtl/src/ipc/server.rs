use crate::handle::{HANDLE_INVALID, HandleBase};

#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub struct Request {
    pub vm_obj: HandleBase,
    pub endpoint: HandleBase,
}

impl Request {
    pub const fn new() -> Self {
        Self {
            vm_obj: HANDLE_INVALID,
            endpoint: HANDLE_INVALID,
        }
    }
}
