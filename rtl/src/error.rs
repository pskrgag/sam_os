#[repr(usize)]
#[derive(Debug)]
pub enum ErrorType {
    InvalidArgument = 1,
    NoOperation = 2,
    Fault = 3,
    NoMemory = 4,
    InvalidHandle = 5,
    TaskDead = 6,
    TryAgain = 7,
    AlreadyExists = 8,
    NotFound = 9,
    Generic = 10,
    InternalError = 11,
    BufferTooSmall = 12,
    BufferTooBig = 13,
    WouldBlock = 14,
    AlreadyConnected = 15,
    PeerDied = 16,
}

impl From<ErrorType> for &str {
    fn from(err: ErrorType) -> &'static str {
        match err {
            ErrorType::WouldBlock => "will block",
            ErrorType::NoMemory => "out of memory",
            ErrorType::Fault => "invalid address",
            ErrorType::AlreadyExists => "already exists",
            ErrorType::NotFound => "not found",
            ErrorType::InvalidArgument => "invalid argument",
            ErrorType::NoOperation => "operation not supported",
            ErrorType::InvalidHandle => "invalid handle",
            ErrorType::TaskDead => "task is dead",
            ErrorType::TryAgain => "try again",
            ErrorType::Generic => "generic error",
            ErrorType::InternalError => "internal error",
            ErrorType::BufferTooSmall => "buffer too small",
            ErrorType::BufferTooBig => "buffer too big",
            ErrorType::AlreadyConnected => "already connected",
            ErrorType::PeerDied => "peer is dead",
        }
    }
}

impl TryFrom<usize> for ErrorType {
    type Error = ();

    fn try_from(value: usize) -> Result<Self, Self::Error> {
        match value {
            _ if value == Self::InvalidArgument as usize => Ok(Self::InvalidArgument),
            _ if value == Self::NoOperation as usize => Ok(Self::NoOperation),
            _ if value == Self::Fault as usize => Ok(Self::Fault),
            _ if value == Self::NoMemory as usize => Ok(Self::NoMemory),
            _ if value == Self::InvalidHandle as usize => Ok(Self::InvalidHandle),
            _ if value == Self::TaskDead as usize => Ok(Self::TaskDead),
            _ if value == Self::TryAgain as usize => Ok(Self::TryAgain),
            _ if value == Self::AlreadyExists as usize => Ok(Self::AlreadyExists),
            _ if value == Self::NotFound as usize => Ok(Self::NotFound),
            _ if value == Self::Generic as usize => Ok(Self::Generic),
            _ if value == Self::InternalError as usize => Ok(Self::InternalError),
            _ if value == Self::BufferTooSmall as usize => Ok(Self::BufferTooSmall),
            _ if value == Self::BufferTooBig as usize => Ok(Self::BufferTooBig),
            _ if value == Self::WouldBlock as usize => Ok(Self::WouldBlock),
            _ if value == Self::AlreadyConnected as usize => Ok(Self::AlreadyConnected),
            _ if value == Self::PeerDied as usize => Ok(Self::PeerDied),
            _ => Err(()),
        }
    }
}

impl From<ErrorType> for usize {
    fn from(value: ErrorType) -> Self {
        value as usize
    }
}
