use crate::error::ErrorType;
use crate::handle::{HANDLE_INVALID, HandleBase};

pub const MESSAGE_WORDS: usize = 5;
pub const MESSAGE_HANDLES: usize = 10;

#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub struct Message {
    pub words: [usize; MESSAGE_WORDS],
    handles: [HandleBase; MESSAGE_HANDLES],
    num_handles: usize,
}

impl Message {
    pub const fn new(words: [usize; MESSAGE_WORDS]) -> Self {
        Self {
            words,
            handles: [HANDLE_INVALID; MESSAGE_HANDLES],
            num_handles: 0,
        }
    }

    pub fn handles(&self) -> &[HandleBase] {
        &self.handles[..self.num_handles]
    }

    pub fn num_handles(&self) -> usize {
        self.num_handles
    }

    pub fn validate(&self) -> Result<(), ErrorType> {
        if self.num_handles > self.handles.len() {
            Err(ErrorType::BufferTooBig)
        } else {
            Ok(())
        }
    }

    pub fn add_handle(&mut self, handle: HandleBase) -> Result<(), ErrorType> {
        if self.num_handles >= self.handles.len() {
            return Err(ErrorType::BufferTooBig);
        }

        self.handles[self.num_handles] = handle;
        self.num_handles += 1;

        Ok(())
    }
}
