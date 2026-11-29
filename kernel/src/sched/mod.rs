use crate::arch::regs::{Context, TrapReason};
use crate::drivers::irq::irq_dispatch;
use crate::syscalls::do_syscall;
use crate::tasks::task::Task;
use crate::tasks::thread::Thread;
use aarch64_cpu::registers::{Readable, ELR_EL1, ESR_EL1, FAR_EL1};
use alloc::sync::Arc;
use core::task::{Context as PollContext, Poll, Waker};
use schedulers::{fair, SchedEntity, Scheduler};

pub mod current;
pub mod schedulers;
pub mod ticks;
pub mod timer;
pub mod timer_object;

unsafe extern "C" {
    fn switch_to(from: *mut Context, to: *const Context);
}

#[inline]
pub fn current() -> Arc<Thread> {
    crate::sched::current::get_current()
}

#[inline]
pub fn current_task() -> Arc<Task> {
    current().task().clone()
}

pub fn insert(thread: Arc<Thread>) {
    let se = thread.se();

    match *se {
        SchedEntity::Fair(_) => {
            // Drop the lock before insert
            drop(se);
            fair::FAIR.insert(thread);
        }
    }
}

pub fn run_nonblocking<F: Future<Output = ()>>(future: F) {
    let mut context = PollContext::from_waker(Waker::noop());
    let mut future = core::pin::pin!(future);

    match future.as_mut().poll(&mut context) {
        Poll::Pending => panic!("Oh no you lied to us"),
        Poll::Ready(()) => {}
    }
}

pub fn run() {
    use crate::sched::current::set_current;

    loop {
        while let Some(thread) = fair::FAIR.pick() {
            set_current(thread.clone());
            thread.task().vms().switch_to();

            let mut future = thread.take_future().unwrap();
            let mut ctx = PollContext::from_waker(thread.waker());

            match future.as_mut().poll(&mut ctx) {
                Poll::Ready(_) => {
                    // Thread is dead. Remove the thread
                    todo!()
                }
                Poll::Pending => {
                    // Account for the runtime
                    fair::FAIR.put_prev_task(&thread);

                    // Return future back
                    thread.put_future(future);

                    // If it was woken during execution (preemption), we have to insert it back
                    if thread.wake_pending() {
                        fair::FAIR.insert(thread.clone());
                    } else {
                        thread.set_sleeping();
                    }
                }
            }
        }

        info!("No tasks\n");

        // TODO: idle thread?
        unsafe {
            core::arch::asm!("wfi");
        }
    }
}

pub async fn userspace_loop(thread: Arc<Thread>) {
    loop {
        // Wait for thread to become running
        let mut ctx = thread.context().await;

        // Switch to the user-space
        unsafe {
            ctx.switch();
        }

        // Handle trap
        match ctx.trap_reason() {
            TrapReason::Syscall => {
                let res = match ctx.try_into() {
                    Ok(args) => do_syscall(args).await,
                    Err(err) => Err(err),
                };
                let res = match res {
                    Ok(res) => res,
                    Err(err) => -(err as isize) as usize,
                };

                ctx.finish_syscall(res);
            }
            TrapReason::Irq => irq_dispatch(),
            _ => todo!(
                "{:?} 0x{:x} 0x{:x} 0x{:x}",
                ctx,
                ELR_EL1.get(),
                ESR_EL1.get(),
                FAR_EL1.get()
            ),
        }

        // Update context if needed
        thread.update_context(ctx);
    }
}
