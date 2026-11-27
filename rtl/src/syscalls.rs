use core::mem::variant_count;

#[repr(usize)]
#[derive(Debug, Copy, Clone)]
pub enum SyscallList {
    Write = 0,
    Yield = 1,
    CreateTask = 2,
    CreatePort = 3,
    VmAllocate = 4,
    CreateVmo = 5,
    VmFree = 6,
    MapVmo = 7,
    MapPhys = 8,
    TaskStart = 9,
    TaskGetVms = 10,
    CloseHandle = 11,
    PortCall = 12,
    PortReceive = 13,
    CloneHandle = 14,
    MapFdt = 15,
    PortReply = 16,
    WaitObject = 17,
    WaitObjectMany = 18,
    PortSend = 19,
    CreateVmoContig = 20,
    VmoGetPhysInfo = 21,
    CreateIrq = 22,
    AckIrq = 23,
    CreateTimer = 24,
    TimerArm = 25,
    CreateServer = 26,
    EndpointSend = 27,
    EndpointReceive = 28,
    EndpointTryReceive = 29,
    ServerConnect = 30,
    ServerWaitConnection = 31,
    ServerTryWaitConnection = 32,
    ServerConnectHandle = 33,
    VmoGetSize = 34,
}

impl TryFrom<usize> for SyscallList {
    type Error = ();

    fn try_from(value: usize) -> Result<Self, Self::Error> {
        if value < variant_count::<Self>() {
            Ok(unsafe { core::mem::transmute::<usize, SyscallList>(value) })
        } else {
            panic!("")
        }
    }
}

impl From<SyscallList> for usize {
    fn from(value: SyscallList) -> Self {
        value as usize
    }
}
