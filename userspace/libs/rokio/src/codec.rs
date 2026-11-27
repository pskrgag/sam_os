use super::endpoint::{Message, ReceivedMessage};
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{Ordering, fence};
use libc::handle::Handle;
use rtl::error::ErrorType;
use rtl::ipc::endpoint::MESSAGE_HANDLES;

pub trait Encode {
    fn encode(&self, writer: &mut Writer) -> Result<(), ErrorType>;
}

pub trait Decode: Sized {
    fn decode(reader: &mut Reader) -> Result<Self, ErrorType>;
}

pub struct Writer {
    ptr: *mut u8,
    size: usize,
    position: usize,
    message: Message,
}

impl Writer {
    /// # Safety
    /// ptr must remain valid for writes of size bytes while the writer is used.
    pub unsafe fn new(ptr: *mut u8, size: usize) -> Self {
        Self {
            ptr,
            size,
            position: 0,
            message: Message::new([0; 5]),
        }
    }

    pub fn write_bytes(&mut self, bytes: &[u8]) -> Result<(), ErrorType> {
        if bytes.len() > self.size - self.position {
            return Err(ErrorType::BufferTooSmall);
        }

        for byte in bytes {
            unsafe { self.ptr.add(self.position).write_volatile(*byte) };
            self.position += 1;
        }

        Ok(())
    }

    pub fn write_len(&mut self, size: usize, bound: usize) -> Result<(), ErrorType> {
        if size > bound {
            return Err(ErrorType::BufferTooBig);
        }

        let size = u32::try_from(size).map_err(|_| ErrorType::BufferTooBig)?;
        size.encode(self)
    }

    pub fn write_string(&mut self, value: &str, bound: usize) -> Result<(), ErrorType> {
        self.write_len(value.len(), bound)?;
        self.write_bytes(value.as_bytes())
    }

    pub fn write_handle(&mut self, handle: &Handle) -> Result<(), ErrorType> {
        self.message.add_handle(unsafe { handle.as_raw() })
    }

    pub fn bytes_written(&self) -> usize {
        self.position
    }

    /// Source handles must remain open until the returned message is sent.
    pub fn message(&self, words: [usize; 5]) -> Message {
        fence(Ordering::SeqCst);

        let mut message = self.message;
        message.words = words;
        message
    }
}

pub struct Reader {
    ptr: *const u8,
    size: usize,
    position: usize,
    handles: [Option<Handle>; MESSAGE_HANDLES],
    next_handle: usize,
}

impl Reader {
    /// # Safety
    /// ptr must remain valid for reads of size bytes while the reader is used.
    /// Concurrent mutation is allowed; decoded values never borrow these bytes.
    pub unsafe fn new(ptr: *const u8, size: usize, message: ReceivedMessage) -> Self {
        fence(Ordering::SeqCst);

        Self {
            ptr,
            size,
            position: 0,
            handles: message.handles,
            next_handle: 0,
        }
    }

    pub fn read_bytes<const N: usize>(&mut self) -> Result<[u8; N], ErrorType> {
        if N > self.size - self.position {
            return Err(ErrorType::BufferTooSmall);
        }

        let mut bytes = [0; N];

        for byte in &mut bytes {
            *byte = unsafe { self.ptr.add(self.position).read_volatile() };
            self.position += 1;
        }

        Ok(bytes)
    }

    pub fn read_len(&mut self, bound: usize) -> Result<usize, ErrorType> {
        let size = usize::try_from(u32::decode(self)?).map_err(|_| ErrorType::InvalidArgument)?;

        if size > bound {
            return Err(ErrorType::BufferTooBig);
        }

        Ok(size)
    }

    pub fn read_string(&mut self, bound: usize) -> Result<String, ErrorType> {
        let size = self.read_len(bound)?;

        if size > self.size - self.position {
            return Err(ErrorType::BufferTooSmall);
        }

        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(size)
            .map_err(|_| ErrorType::NoMemory)?;

        for _ in 0..size {
            bytes.push(u8::decode(self)?);
        }

        String::from_utf8(bytes).map_err(|_| ErrorType::InvalidArgument)
    }

    pub fn read_handle(&mut self) -> Result<Handle, ErrorType> {
        let handle = self
            .handles
            .get_mut(self.next_handle)
            .and_then(Option::take)
            .ok_or(ErrorType::InvalidHandle)?;

        self.next_handle += 1;
        Ok(handle)
    }

    pub fn finish(self) -> Result<(), ErrorType> {
        if self.position != self.size || self.handles.iter().any(Option::is_some) {
            return Err(ErrorType::InvalidArgument);
        }

        Ok(())
    }
}

/// # Safety
/// ptr must be valid for reads of size bytes throughout decoding.
/// Concurrent mutation is allowed. message must describe this payload.
pub unsafe fn decode<T: Decode>(
    ptr: *const u8,
    size: usize,
    message: ReceivedMessage,
) -> Result<T, ErrorType> {
    let mut reader = unsafe { Reader::new(ptr, size, message) };
    let value = T::decode(&mut reader)?;

    reader.finish()?;
    Ok(value)
}

macro_rules! integer {
    ($($tp:ty),*) => {
        $(
            impl Encode for $tp {
                fn encode(&self, writer: &mut Writer) -> Result<(), ErrorType> {
                    writer.write_bytes(&self.to_le_bytes())
                }
            }

            impl Decode for $tp {
                fn decode(reader: &mut Reader) -> Result<Self, ErrorType> {
                    Ok(Self::from_le_bytes(reader.read_bytes()?))
                }
            }
        )*
    };
}

integer!(u8, i8, u16, i16, u32, i32, u64, i64);

impl Encode for usize {
    fn encode(&self, writer: &mut Writer) -> Result<(), ErrorType> {
        let value = u64::try_from(*self).map_err(|_| ErrorType::BufferTooBig)?;
        value.encode(writer)
    }
}

impl Decode for usize {
    fn decode(reader: &mut Reader) -> Result<Self, ErrorType> {
        Self::try_from(u64::decode(reader)?).map_err(|_| ErrorType::InvalidArgument)
    }
}

impl Encode for bool {
    fn encode(&self, writer: &mut Writer) -> Result<(), ErrorType> {
        u8::from(*self).encode(writer)
    }
}

impl Decode for bool {
    fn decode(reader: &mut Reader) -> Result<Self, ErrorType> {
        match u8::decode(reader)? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(ErrorType::InvalidArgument),
        }
    }
}
