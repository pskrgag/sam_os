use crate::drivers::fdt::fdt;
use crate::ipc::endpoint::{Endpoint, Message};
use crate::ipc::server::Server;
use crate::logger::print_str;
use crate::object::{
    capabilities::{Capability, CapabilityMask},
    factory_object::Factory,
    handle::Handle,
    port_object::Port,
    {WaitManyArg, wait_many},
};
use crate::{
    irq::IrqObject,
    mm::{
        user_buffer::UserPtr,
        vmm::{vmo::VmObject, vms::Vms},
    },
    sched::{current_task, timer_object::TimerObject},
    tasks::{task::Task, thread::Thread},
};
use adt::vec::Vec;
use alloc::string::String;
use alloc::string::ToString;
use hal::address::*;
use rtl::handle::{HANDLE_INVALID, HandleBase};
use rtl::ipc::server::Request as ConnectionRequest;
use rtl::signal::{Signal, Signals, WaitEntry};
use rtl::vmm::MappingType;
use rtl::{error::ErrorType, ipc::IpcMessage, syscalls::SyscallList};

#[derive(Debug)]
pub struct SyscallArgs {
    number: SyscallList,
    args: [usize; 7],
}

impl SyscallArgs {
    pub fn new(number: usize, args: [usize; 7]) -> Option<Self> {
        Some(Self {
            number: SyscallList::try_from(number).unwrap(),
            args,
        })
    }

    pub fn number(&self) -> SyscallList {
        self.number
    }

    pub fn arg<T: From<usize>>(&self, n: usize) -> T {
        self.args[n].into()
    }

    pub fn try_arg<T: TryFrom<usize>>(&self, n: usize) -> Result<T, <T as TryFrom<usize>>::Error> {
        self.args[n].try_into()
    }

    pub fn args(&self) -> [usize; 7] {
        self.args
    }
}

fn read_user_string(source: usize, size: usize) -> Result<String, ErrorType> {
    let name = UserPtr::new_array(source as *const u8, size);
    let name = name.read_on_heap()?;
    let name = core::str::from_utf8(&name)
        .map_err(|_| ErrorType::InvalidArgument)?
        .to_string();

    Ok(name)
}

pub async fn do_syscall(args: SyscallArgs) -> Result<usize, ErrorType> {
    let task = current_task();

    // info!("{} --> {:?}\n", task.name(), args.number());

    let res = match args.number() {
        SyscallList::Write => {
            let str = UserPtr::new_array(args.arg::<usize>(0) as *const u8, args.arg(1));

            do_write(&str.read_on_heap()?);
            Ok(0)
        }
        SyscallList::CreateTask => {
            let name = read_user_string(args.arg(1), args.arg(2))?;
            let mut table = task.handle_table().await?;

            let factory = table
                .find::<Factory>(args.arg(0), CapabilityMask::any())
                .ok_or(ErrorType::InvalidHandle)?;

            Ok(table.add(factory.create_task(name.as_str())?))
        }
        SyscallList::CreatePort => {
            let mut table = task.handle_table().await?;
            let factory = table
                .find::<Factory>(args.arg(0), CapabilityMask::any())
                .ok_or(ErrorType::InvalidHandle)?;

            let handle = factory.create_port()?;
            Ok(table.add(handle))
        }
        SyscallList::CreateServer => {
            let mut table = task.handle_table().await?;
            let factory = table
                .find::<Factory>(args.arg(0), CapabilityMask::any())
                .ok_or(ErrorType::InvalidHandle)?;

            Ok(table.add(factory.create_server()?))
        }
        SyscallList::EndpointSend => {
            let user_message = UserPtr::new(args.arg::<usize>(1) as *const Message);
            let message = user_message.read().ok_or(ErrorType::Fault)?;
            let endpoint = {
                let table = task.handle_table().await?;

                table
                    .find::<Endpoint>(args.arg(0), CapabilityMask::from(Capability::Send))
                    .ok_or(ErrorType::InvalidHandle)?
            };

            endpoint.send(message).await.map(|_| 0)
        }
        SyscallList::EndpointReceive | SyscallList::EndpointTryReceive => {
            let mut user_message = UserPtr::new(args.arg::<usize>(1) as *mut Message);
            let endpoint = {
                let table = task.handle_table().await?;

                table
                    .find::<Endpoint>(args.arg(0), CapabilityMask::from(Capability::Receive))
                    .ok_or(ErrorType::InvalidHandle)?
            };

            let message = if matches!(args.number(), SyscallList::EndpointReceive) {
                endpoint.receive().await?
            } else {
                endpoint.try_receive()?
            };

            let mut table = task.handle_table().await?;
            let mut raw = Message::new(message.words);

            for _ in message.handles.iter().flatten() {
                raw.add_handle(table.reserve_id()).unwrap();
            }

            user_message.write(&raw)?;

            for (id, handle) in
                core::iter::zip(raw.handles(), message.handles.into_iter().flatten())
            {
                table.add_reserved(*id, handle);
            }

            Ok(0)
        }
        SyscallList::ServerConnect => {
            let mut table = task.handle_table().await?;
            let server = table
                .find::<Server>(args.arg(0), CapabilityMask::from(Capability::Connect))
                .ok_or(ErrorType::InvalidHandle)?;
            let vm_obj = table
                .find::<VmObject>(args.arg(1), CapabilityMask::any())
                .ok_or(ErrorType::InvalidHandle)?;
            let endpoint = server.connect(&vm_obj)?;

            Ok(table.add(endpoint))
        }
        SyscallList::ServerWaitConnection | SyscallList::ServerTryWaitConnection => {
            let mut user_request = UserPtr::new(args.arg::<usize>(1) as *mut ConnectionRequest);
            let server = {
                let table = task.handle_table().await?;

                table
                    .find::<Server>(args.arg(0), CapabilityMask::from(Capability::Wait))
                    .filter(|server| server.is_owner(&task))
                    .ok_or(ErrorType::InvalidHandle)?
            };

            let request = if matches!(args.number(), SyscallList::ServerWaitConnection) {
                server.wait_connection().await?
            } else {
                server.try_wait_connection()?
            };

            let mut table = task.handle_table().await?;
            let raw = ConnectionRequest {
                vm_obj: table.reserve_id(),
                endpoint: table.reserve_id(),
            };

            user_request.write(&raw)?;
            table.add_reserved(raw.vm_obj, request.vm_obj);
            table.add_reserved(raw.endpoint, request.endpoint);

            Ok(0)
        }
        SyscallList::ServerConnectHandle => {
            let mut table = task.handle_table().await?;
            let server = table
                .find::<Server>(args.arg(0), CapabilityMask::from(Capability::Connect))
                .ok_or(ErrorType::InvalidHandle)?;

            Ok(table.add(Handle::new(
                server,
                CapabilityMask::from(Capability::Connect),
            )))
        }
        SyscallList::VmAllocate => {
            let table = task.handle_table().await?;
            let vms = table
                .find::<Vms>(args.arg(0), CapabilityMask::any())
                .ok_or(ErrorType::InvalidHandle)?;

            vms.vm_allocate(
                args.arg(1),
                args.try_arg(2).map_err(|_| ErrorType::InvalidArgument)?,
                None,
            )
            .await
            .map(|x| x.bits())
        }
        SyscallList::VmFree => {
            let table = task.handle_table().await?;
            let vms = table
                .find::<Vms>(args.arg(0), CapabilityMask::any())
                .ok_or(ErrorType::InvalidHandle)?;

            vms.vm_free(args.arg(1), args.arg(2)).await.map(|_| 0)
        }
        SyscallList::CreateVmo => {
            let mut table = task.handle_table().await?;
            let factory = table
                .find::<Factory>(args.arg(0), CapabilityMask::any())
                .ok_or(ErrorType::InvalidHandle)?;

            Ok(table.add(factory.create_vmo(
                args.arg(1),
                args.try_arg(2).map_err(|_| ErrorType::InvalidArgument)?,
            )?))
        }
        SyscallList::CreateVmoContig => {
            let mut table = task.handle_table().await?;
            let factory = table
                .find::<Factory>(args.arg(0), CapabilityMask::any())
                .ok_or(ErrorType::InvalidHandle)?;

            Ok(table.add(factory.create_vmo_contig(
                args.arg(1),
                args.try_arg(2).map_err(|_| ErrorType::InvalidArgument)?,
            )?))
        }
        SyscallList::VmoGetSize => {
            let table = task.handle_table().await?;
            let vmo = table
                .find::<VmObject>(args.arg(0), CapabilityMask::any())
                .ok_or(ErrorType::InvalidHandle)?;

            Ok(vmo.size())
        }
        SyscallList::VmoGetPhysInfo => {
            let table = task.handle_table().await?;
            let vmo = table
                .find::<VmObject>(args.arg(0), CapabilityMask::from(Capability::GetPhysInfo))
                .ok_or(ErrorType::InvalidHandle)?;

            vmo.get_phys_info()
                .map(|pa| pa.bits())
                .ok_or(ErrorType::InvalidArgument)
        }
        SyscallList::MapVmo => {
            let table = task.handle_table().await?;
            let vms = table
                .find::<Vms>(args.arg(0), CapabilityMask::any())
                .ok_or(ErrorType::InvalidHandle)?;
            let vmo = table
                .find::<VmObject>(args.arg(1), CapabilityMask::any())
                .ok_or(ErrorType::InvalidHandle)?;
            let to: VirtAddr = args.arg(2);
            let tp: MappingType = args.try_arg(3).map_err(|_| ErrorType::InvalidArgument)?;

            if tp.is_greater(vmo.mapping_type()) {
                return Err(ErrorType::InvalidArgument);
            }

            let va_range = if to == VirtAddr::from_bits(0) {
                None
            } else {
                Some(MemRange::new(to, vmo.size()))
            };

            vms.vm_map_vmo(va_range, vmo, tp).await.map(|x| x.into())
        }
        SyscallList::MapPhys => {
            let table = task.handle_table().await?;
            let vms = table
                .find::<Vms>(args.arg(0), CapabilityMask::from(Capability::MapPhys))
                .ok_or(ErrorType::InvalidHandle)?;

            vms.map_phys(args.arg(1), args.arg(2))
                .await
                .map(|x| x as usize)
        }
        SyscallList::Yield => {
            Thread::self_yield();
            Ok(0)
        }
        SyscallList::TaskStart => {
            let table = task.handle_table().await?;
            let task = table
                .find::<Task>(args.arg(0), CapabilityMask::any())
                .ok_or(ErrorType::InvalidHandle)?;

            let obj = if args.arg::<HandleBase>(1) != HANDLE_INVALID {
                Some(
                    table
                        .find_raw_handle(args.arg(2))
                        .cloned()
                        .ok_or(ErrorType::InvalidHandle)?,
                )
            } else {
                None
            };

            if let Some(handle) = &obj {
                let object = handle.obj_poly().ok_or(ErrorType::InvalidHandle)?;

                if object.as_any().is::<Endpoint>() {
                    return Err(ErrorType::InvalidHandle);
                }
            }

            task.start(args.arg(1), obj).await.map(|_| 0)
        }
        SyscallList::TaskGetVms => {
            let mut table = task.handle_table().await?;
            let task = table
                .find::<Task>(args.arg(0), CapabilityMask::any())
                .ok_or(ErrorType::InvalidHandle)?;
            let vms = task.vms();

            Ok(table.add(Handle::new(vms.clone(), CapabilityMask::any())))
        }
        SyscallList::PortCall => {
            let port = {
                let table = task.handle_table().await?;

                table
                    .find::<Port>(args.arg(0), CapabilityMask::from(Capability::Call))
                    .ok_or(ErrorType::InvalidHandle)?
            };

            port.call(UserPtr::new(args.arg::<usize>(1) as *mut IpcMessage))
                .await
        }
        SyscallList::PortReply => {
            let msg = UserPtr::new(args.arg::<usize>(2) as *mut IpcMessage);
            let port = {
                let table = task.handle_table().await?;

                table
                    .find::<Port>(args.arg(0), CapabilityMask::from(Capability::Send))
                    .ok_or(ErrorType::InvalidHandle)?
            };

            port.reply(args.arg(1), msg).await.map(|_| 0)
        }
        SyscallList::PortReceive => {
            let in_msg = UserPtr::new(args.arg::<usize>(1) as *mut IpcMessage);
            let port = {
                let table = task.handle_table().await?;

                table
                    .find::<Port>(args.arg(0), CapabilityMask::from(Capability::Receive))
                    .ok_or(ErrorType::InvalidHandle)?
            };

            port.receive(in_msg).await
        }
        SyscallList::PortSend => {
            let in_msg = UserPtr::new(args.arg::<usize>(1) as *mut IpcMessage);
            let port = {
                let table = task.handle_table().await?;

                table
                    .find::<Port>(args.arg(0), CapabilityMask::from(Capability::Receive))
                    .ok_or(ErrorType::InvalidHandle)?
            };

            port.send(in_msg).await.map(|_| 0)
        }
        SyscallList::CloseHandle => {
            let mut table = task.handle_table().await?;

            if table.remove(args.arg(0)) {
                Ok(0)
            } else {
                Err(ErrorType::InvalidHandle)
            }
        }
        SyscallList::CloneHandle => {
            let mut table = task.handle_table().await?;
            let obj = table
                .find_raw_handle(args.arg(0))
                .cloned()
                .ok_or(ErrorType::InvalidHandle)?;

            Ok(table.add(obj))
        }
        SyscallList::MapFdt => {
            let fdt_pa: PhysAddr = fdt().base.into();
            let fdt_size = fdt().size;

            task.vms()
                .map_phys(fdt_pa, fdt_size)
                .await
                .map(|x| x as usize)
        }
        SyscallList::WaitObject => {
            let sig: Signals = args.try_arg(1)?;
            let obj = {
                let table = task.handle_table().await?;

                table
                    .find_poly(args.arg(0), CapabilityMask::from(Capability::Wait))
                    .ok_or(ErrorType::InvalidHandle)?
            };

            obj.wait_signal(sig).await.map(|_| 0)
        }
        SyscallList::WaitObjectMany => {
            let mut user_ptr =
                UserPtr::new_array(args.arg::<usize>(0) as *mut WaitEntry, args.arg(1));
            let mut user_wait_entries = user_ptr.read_on_heap()?;
            let mut wait_entries = Vec::new();

            {
                let table = task.handle_table().await?;

                for e in user_wait_entries.iter().map(|x| {
                    Ok(WaitManyArg {
                        obj: table
                            .find_poly(x.handle, CapabilityMask::from(Capability::Wait))
                            .ok_or(ErrorType::InvalidHandle)?,
                        waitfor: x.waitfor,
                        pending: Signal::None.into(),
                    })
                }) {
                    wait_entries.try_push(e?)?;
                }
            }

            wait_many(&mut wait_entries).await?;

            for (user, kernel) in core::iter::zip(user_wait_entries.iter_mut(), wait_entries.iter())
            {
                user.pendind = kernel.pending;
            }

            user_ptr.write_array(&user_wait_entries)?;
            Ok(0)
        }
        SyscallList::CreateIrq => {
            let mut table = task.handle_table().await?;
            let factory = table
                .find::<Factory>(args.arg(0), CapabilityMask::any())
                .ok_or(ErrorType::InvalidHandle)?;

            let trigger = args.try_arg(2).map_err(|_| ErrorType::InvalidArgument)?;

            Ok(table.add(factory.create_irq(args.arg(1), trigger)?))
        }
        SyscallList::CreateTimer => {
            let mut table = task.handle_table().await?;
            let factory = table
                .find::<Factory>(args.arg(0), CapabilityMask::any())
                .ok_or(ErrorType::InvalidHandle)?;

            Ok(table.add(factory.create_timer()?))
        }
        SyscallList::TimerArm => {
            let timer = {
                let table = task.handle_table().await?;

                table
                    .find::<TimerObject>(args.arg(0), CapabilityMask::from(Capability::Wait))
                    .ok_or(ErrorType::InvalidHandle)?
            };
            let deadline = core::time::Duration::from_nanos(args.arg::<usize>(1) as u64);

            timer.arm(deadline).map(|_| 0)
        }
        SyscallList::AckIrq => {
            let irq = {
                let table = task.handle_table().await?;

                table
                    .find::<IrqObject>(args.arg(0), CapabilityMask::any())
                    .ok_or(ErrorType::InvalidHandle)?
            };

            irq.ack().map(|_| 0)
        }
    };

    // info!("{} <-- {:?}\n", task.name(), args.number());
    res
}

fn do_write(string: &[u8]) {
    let str = unsafe { core::str::from_utf8_unchecked(string) };
    // let str = alloc::format!("{} --> {str}\n", current_task().name());
    print_str(str);
}
