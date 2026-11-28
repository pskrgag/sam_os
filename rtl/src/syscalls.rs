use core::mem::variant_count;

#[repr(usize)]
#[derive(Debug, Copy, Clone)]
pub enum SyscallList {
    Write = 0,
    Yield = 1,
    CreateTask = 2,
    VmAllocate = 3,
    CreateVmo = 4,
    VmFree = 5,
    MapVmo = 6,
    MapPhys = 7,
    TaskStart = 8,
    TaskGetVms = 9,
    CloseHandle = 10,
    CloneHandle = 11,
    MapFdt = 12,
    WaitObject = 13,
    WaitObjectMany = 14,
    CreateVmoContig = 15,
    VmoGetPhysInfo = 16,
    CreateIrq = 17,
    AckIrq = 18,
    CreateTimer = 19,
    TimerArm = 20,
    CreateServer = 21,
    EndpointSend = 22,
    EndpointReceive = 23,
    EndpointTryReceive = 24,
    ServerConnect = 25,
    ServerWaitConnection = 26,
    ServerTryWaitConnection = 27,
    ServerConnectHandle = 28,
    VmoGetSize = 29,
}

impl TryFrom<usize> for SyscallList {
    type Error = ();

    fn try_from(value: usize) -> Result<Self, Self::Error> {
        if value < variant_count::<Self>() {
            Ok(unsafe { core::mem::transmute::<usize, SyscallList>(value) })
        } else {
            panic!("Cannot translate value {value}");
        }
    }
}

impl From<SyscallList> for usize {
    fn from(value: SyscallList) -> Self {
        value as usize
    }
}
