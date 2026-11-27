// Runtime template embedded privately in generated bindings.
use libc::factory::factory;
use libc::vmm::vm_object::VmObject;
use libc::vmm::vms::vms;
use rokio::codec::{Decode, Encode, Writer, decode};
use rokio::endpoint::{Endpoint, Message, ReceivedMessage};
use rokio::mutex::Mutex;
use rokio::server::{Request, Server};
use rtl::error::ErrorType;
use rtl::vmm::MappingType;

const READY: usize = 0;
const CALL: usize = 1;
const REPLY: usize = 2;
const VERSION: usize = 2;

struct Buffer {
    vm_obj: VmObject,
    address: usize,
    size: usize,
}

impl Buffer {
    fn map(vm_obj: VmObject, required: usize) -> Result<Self, ErrorType> {
        let size = vm_obj.size()?;

        if size < required.max(1) {
            return Err(ErrorType::BufferTooSmall);
        }

        let address = vms()
            .map_vm_object(&vm_obj, None, MappingType::Data)?
            .into();

        Ok(Self {
            vm_obj,
            address,
            size,
        })
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        let _ = vms().vm_free(self.address as *mut u8, self.size);
    }
}

struct Channel {
    endpoint: Endpoint,
    buffer: Buffer,
    request_size: usize,
    response_size: usize,
    sequence: usize,
}

/// Serializes shared calls. Cancellation or a transport error closes the channel.
pub struct Client {
    channel: Mutex<Option<Channel>>,
}

impl Client {
    pub async fn connect(
        server: &Server,
        request_size: usize,
        response_size: usize,
    ) -> Result<Self, ErrorType> {
        let size = request_size
            .checked_add(response_size)
            .ok_or(ErrorType::InvalidArgument)?;
        let vm_obj = factory().create_vm_object(size.max(1), MappingType::Data)?;
        let buffer = Buffer::map(vm_obj, size)?;
        let endpoint = server.connect(&buffer.vm_obj)?;
        let ready = endpoint.receive().await?;

        if ready.words != [READY, VERSION, request_size, response_size, 0]
            || ready.handles.iter().any(Option::is_some)
        {
            return Err(ErrorType::InvalidArgument);
        }

        Ok(Self {
            channel: Mutex::new(Some(Channel {
                endpoint,
                buffer,
                request_size,
                response_size,
                sequence: 0,
            })),
        })
    }

    pub async fn call<T: Encode, R: Decode>(
        &self,
        method: usize,
        value: &T,
    ) -> Result<R, ErrorType> {
        // The future owns the channel until completion, so cancellation closes it
        // and cannot permit another call to overwrite a still-active request.
        let mut slot = self.channel.lock().await?;
        let mut channel = slot.take().ok_or(ErrorType::PeerDied)?;
        let next = channel
            .sequence
            .checked_add(1)
            .ok_or(ErrorType::InvalidArgument)?;
        let message = {
            let mut writer =
                unsafe { Writer::new(channel.buffer.address as *mut u8, channel.request_size) };

            value.encode(&mut writer)?;
            writer.message([CALL, method, channel.sequence, writer.bytes_written(), 0])
        };

        channel.endpoint.send(&message)?;

        let response = channel.endpoint.receive().await?;
        let size = response.words[3];
        let status = response.words[4];

        if response.words != [REPLY, method, channel.sequence, size, status]
            || size > channel.response_size
        {
            return Err(ErrorType::InvalidArgument);
        }

        let result = if status == 0 {
            let address = channel.buffer.address + channel.request_size;
            Ok(unsafe { decode(address as *const u8, size, response) }?)
        } else {
            if size != 0 || response.handles.iter().any(Option::is_some) {
                return Err(ErrorType::InvalidArgument);
            }

            let error = ErrorType::try_from(status).map_err(|_| ErrorType::InvalidArgument)?;
            Err(error)
        };

        channel.sequence = next;
        *slot = Some(channel);
        result
    }
}

/// Server side of the initial single-request shared-buffer protocol.
pub struct Connection {
    channel: Channel,
    pending: Option<usize>,
}

impl Connection {
    pub fn accept(
        request: Request,
        request_size: usize,
        response_size: usize,
    ) -> Result<Self, ErrorType> {
        let size = request_size
            .checked_add(response_size)
            .ok_or(ErrorType::InvalidArgument)?;
        let buffer = Buffer::map(request.vm_obj, size)?;

        request.endpoint.send(&Message::new([
            READY,
            VERSION,
            request_size,
            response_size,
            0,
        ]))?;

        Ok(Self {
            channel: Channel {
                endpoint: request.endpoint,
                buffer,
                request_size,
                response_size,
                sequence: 0,
            },
            pending: None,
        })
    }

    pub async fn receive(&mut self) -> Result<ReceivedMessage, ErrorType> {
        if self.pending.is_some() {
            return Err(ErrorType::InvalidArgument);
        }

        let message = self.channel.endpoint.receive().await?;
        let method = message.words[1];
        let size = message.words[3];

        if message.words != [CALL, method, self.channel.sequence, size, 0]
            || size > self.channel.request_size
        {
            return Err(ErrorType::InvalidArgument);
        }

        self.pending = Some(method);
        Ok(message)
    }

    pub fn decode<T: Decode>(&self, message: ReceivedMessage) -> Result<T, ErrorType> {
        let size = message.words[3];

        if size > self.channel.request_size {
            return Err(ErrorType::BufferTooBig);
        }

        unsafe { decode(self.channel.buffer.address as *const u8, size, message) }
    }

    pub fn reply<T: Encode>(&mut self, value: &T) -> Result<(), ErrorType> {
        let address = self.channel.buffer.address + self.channel.request_size;
        let mut writer = unsafe { Writer::new(address as *mut u8, self.channel.response_size) };

        value.encode(&mut writer)?;
        self.send_reply(writer.message([0, 0, 0, writer.bytes_written(), 0]))
    }

    pub fn reply_error(&mut self, error: ErrorType) -> Result<(), ErrorType> {
        self.send_reply(Message::new([0, 0, 0, 0, error.into()]))
    }

    fn send_reply(&mut self, mut message: Message) -> Result<(), ErrorType> {
        let method = self.pending.ok_or(ErrorType::InvalidArgument)?;
        let next = self
            .channel
            .sequence
            .checked_add(1)
            .ok_or(ErrorType::InvalidArgument)?;

        message.words[0] = REPLY;
        message.words[1] = method;
        message.words[2] = self.channel.sequence;
        self.channel.endpoint.send(&message)?;
        self.channel.sequence = next;
        self.pending = None;
        Ok(())
    }
}
