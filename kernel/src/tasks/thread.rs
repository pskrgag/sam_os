use super::task::Task;
use crate::arch::regs::Context;
use crate::object::KernelObjectBase;
use crate::sched::schedulers::{fair::FairEntity, SchedEntity};
use crate::sync::spinlock::SpinlockGuard;
use crate::sync::Spinlock;
use crate::tasks::task::kernel_task;
use alloc::boxed::Box;
use alloc::sync::{Arc, Weak};
use bitmask::bitmask;
use core::mem::ManuallyDrop;
use core::pin::Pin;
use core::sync::atomic::{AtomicUsize, Ordering};
use core::task::{Context as PollContext, Poll, RawWaker, RawWakerVTable, Waker};
use core::time::Duration;
use hal::address::*;
use hal::arch::PAGE_SIZE;
use rtl::error::ErrorType;
use rtl::linker_var;
use rtl::signal::Signal;
use rtl::vmm::MappingType;
use spin::Once;

const USER_THREAD_STACK_PAGES: usize = 2000;
const KERNEL_STACK_PAGES: usize = 100;

bitmask! {
    pub mask ThreadFlags: u8 where flags ThreadFlag {
        None = 0,
        NeedResched = (1 << 0),
        WakePending = (1 << 1),
    }
}

pub struct ThreadInner {
    arch_ctx: Option<Context>,
    stack: MemRange<VirtAddr>,
    flags: ThreadFlags,
}

impl ThreadInner {
    pub fn new(stack: MemRange<VirtAddr>) -> Self {
        Self {
            arch_ctx: None,
            stack,
            flags: ThreadFlag::None.into(),
        }
    }

    pub fn init_context(&mut self, ep: VirtAddr, user_stack: VirtAddr, arg: usize) {
        self.arch_ctx = Some(Context::new(ep, user_stack, arg));
    }

    pub fn take_context(&mut self) -> Option<Context> {
        self.arch_ctx.take()
    }

    pub fn set_context(&mut self, ctx: Context) {
        self.arch_ctx = Some(ctx)
    }

    pub fn check_clear_flags(&mut self, flags: ThreadFlags) -> ThreadFlags {
        let res = self.flags & flags;

        self.flags &= !flags;
        res
    }

    pub fn set_flags(&mut self, flags: ThreadFlags) {
        self.flags |= flags;
    }
}

#[derive(PartialEq, Copy, Clone, Debug)]
#[repr(usize)]
pub enum ThreadState {
    Initialized = 0,
    Running = 1,
    Sleeping = 2,
    Dying = 3,
    Dead = 4,
}

impl TryFrom<usize> for ThreadState {
    type Error = ErrorType;

    fn try_from(value: usize) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Initialized),
            1 => Ok(Self::Running),
            2 => Ok(Self::Sleeping),
            3 => Ok(Self::Dying),
            4 => Ok(Self::Dead),
            _ => Err(ErrorType::InvalidArgument),
        }
    }
}

pub struct Thread {
    id: u16,
    task: Arc<Task>,
    preemtion: AtomicUsize,
    inner: Spinlock<ThreadInner>,
    future: Spinlock<Option<Pin<Box<dyn Future<Output = ()> + Send>>>>,
    se: Spinlock<SchedEntity>,
    waker: Once<ThreadWaker>,
    base: KernelObjectBase,
    state: AtomicUsize,
    preemtion_counter: AtomicUsize,
}

crate::kernel_object!(Thread, Signal::None.into());

struct ThreadWaker {
    waker: Waker,
    wake: fn(Arc<Thread>),
}

impl ThreadWaker {
    const VTABLE: RawWakerVTable =
        RawWakerVTable::new(Self::clone, Self::wake, Self::wake_by_ref, Self::drop);

    unsafe fn clone(data: *const ()) -> RawWaker {
        let weak = ManuallyDrop::new(unsafe { Weak::<Thread>::from_raw(data.cast()) });
        let cloned = Weak::clone(&weak);

        RawWaker::new(Weak::into_raw(cloned).cast(), &Self::VTABLE)
    }

    unsafe fn wake(data: *const ()) {
        let weak = unsafe { Weak::<Thread>::from_raw(data.cast()) };

        Self::notify(&weak);
    }

    unsafe fn wake_by_ref(data: *const ()) {
        let weak = ManuallyDrop::new(unsafe { Weak::<Thread>::from_raw(data.cast()) });

        Self::notify(&weak);
    }

    unsafe fn drop(data: *const ()) {
        drop(unsafe { Weak::<Thread>::from_raw(data.cast()) });
    }

    fn notify(weak: &Weak<Thread>) {
        if let Some(thread) = weak.upgrade() {
            if matches!(thread.state(), ThreadState::Dying | ThreadState::Dead) {
                return;
            }

            thread
                .inner
                .lock_irqsave()
                .set_flags(ThreadFlag::WakePending.into());

            if thread.state() == ThreadState::Sleeping {
                thread.set_running();

                let cached = thread.waker.get().unwrap();
                (cached.wake)(thread);
            }
        }
    }
}

impl Thread {
    pub async fn new(task: Arc<Task>, id: u16) -> Option<Arc<Thread>> {
        let kernel_stack = kernel_task()
            .vms()
            .vm_allocate(KERNEL_STACK_PAGES * PAGE_SIZE, MappingType::Data, None)
            .await
            .expect("Failed to allocate kernel stack");

        Arc::try_new(Self {
            id,
            inner: Spinlock::new(ThreadInner::new(MemRange::new(
                kernel_stack,
                KERNEL_STACK_PAGES * PAGE_SIZE,
            ))),
            se: Spinlock::new(SchedEntity::Fair(FairEntity::new(1))),
            preemtion: AtomicUsize::new(0),
            task,
            state: AtomicUsize::new(ThreadState::Initialized as usize),
            base: KernelObjectBase::new(),
            preemtion_counter: 0.into(),
            future: Spinlock::new(None),
            waker: Once::new(),
        })
        .ok()
    }

    pub fn initial() -> Option<Arc<Thread>> {
        unsafe extern "C" {
            static __STACK_START: usize;
        }

        let stack_start = linker_var!(__STACK_START);

        Arc::try_new(Self {
            id: 0,
            inner: Spinlock::new(ThreadInner::new(MemRange::new(stack_start.into(), 0x50000))),
            preemtion: AtomicUsize::new(0),
            task: kernel_task().clone(),
            state: AtomicUsize::new(ThreadState::Initialized as usize),
            base: KernelObjectBase::new(),
            preemtion_counter: 0.into(),
            future: Spinlock::new(None),
            se: Spinlock::new(SchedEntity::Fair(FairEntity::new(1))),
            waker: Once::new(),
        })
        .ok()
    }

    pub fn id(&self) -> u16 {
        self.id
    }

    pub fn task(&self) -> &Arc<Task> {
        &self.task
    }

    pub fn init_waker(self: &Arc<Self>, wake: fn(Arc<Thread>)) {
        self.waker.call_once(|| {
            let weak = Arc::downgrade(self);
            let raw = RawWaker::new(Weak::into_raw(weak).cast(), &ThreadWaker::VTABLE);

            ThreadWaker {
                waker: unsafe { Waker::from_raw(raw) },
                wake,
            }
        });
    }

    pub fn waker(&self) -> &Waker {
        &self
            .waker
            .get()
            .expect("Thread waker is not initialized")
            .waker
    }

    pub async fn start_kernel<F: Future<Output = ()> + Send + 'static>(
        self: &Arc<Thread>,
        f: F,
    ) -> Result<(), ErrorType> {
        let vms = self.task.vms();
        let user_stack = vms
            .vm_allocate(USER_THREAD_STACK_PAGES * PAGE_SIZE, MappingType::Data, None)
            .await
            .expect("Failed to allocate kernel stack");

        let mut inner = self.inner.lock_irqsave();

        inner.init_context(
            VirtAddr::null(),
            VirtAddr::from(user_stack.bits() + USER_THREAD_STACK_PAGES * PAGE_SIZE),
            0x0,
        );
        drop(inner);

        self.set_future(f)?;
        self.set_running();
        Ok(())
    }

    pub async fn init_user(self: &Arc<Thread>, ep: VirtAddr, args: Option<usize>) {
        let vms = self.task.vms();
        let user_stack = vms
            .vm_allocate(USER_THREAD_STACK_PAGES * PAGE_SIZE, MappingType::Data, None)
            .await
            .expect("Failed to allocate user stack");

        let mut inner = self.inner.lock_irqsave();

        inner.init_context(
            ep,
            VirtAddr::from(user_stack.bits() + USER_THREAD_STACK_PAGES * PAGE_SIZE),
            args.unwrap_or(0),
        );
    }

    fn set_state(self: &Arc<Self>, state: ThreadState) {
        self.state.store(state as usize, Ordering::Relaxed);
    }

    pub fn set_dying(self: &Arc<Self>) {
        self.set_state(ThreadState::Dying);
    }

    pub fn set_running(self: &Arc<Self>) {
        self.set_state(ThreadState::Running);
    }

    pub fn set_sleeping(self: &Arc<Self>) {
        self.set_state(ThreadState::Sleeping);
    }

    pub fn start_user(self: &Arc<Self>) -> Result<(), ErrorType> {
        use crate::sched::userspace_loop;

        self.set_future(userspace_loop(self.clone()))?;
        self.set_running();
        Ok(())
    }

    fn set_future<F: Future<Output = ()> + Send + 'static>(
        &self,
        future: F,
    ) -> Result<(), ErrorType> {
        let future = Box::into_pin(Box::try_new(future).map_err(|_| ErrorType::NoMemory)?);

        *self.future.lock() = Some(future);
        Ok(())
    }

    pub fn take_future(&self) -> Option<Pin<Box<dyn Future<Output = ()> + Send>>> {
        self.future.lock().take()
    }

    pub fn put_future(&self, future: Pin<Box<dyn Future<Output = ()> + Send>>) {
        let mut slot = self.future.lock();

        assert!(slot.is_none());
        *slot = Some(future);
    }

    fn request_resched(self: &Arc<Self>) {
        self.inner.lock_irqsave().set_flags(ThreadFlag::NeedResched.into());
    }

    fn disable_preemtion(self: &Arc<Self>) {
        self.preemtion_counter.fetch_add(1, Ordering::Relaxed);
    }

    fn enable_preemtion(self: &Arc<Self>) {
        let enable = self.preemtion_counter.fetch_sub(1, Ordering::Relaxed) == 1;

        if enable {
            self.request_resched();
        }
    }

    pub fn is_preemtion_enabled(self: &Arc<Self>) -> bool {
        self.preemtion_counter.load(Ordering::Relaxed) == 0
    }

    pub fn with_disabled_preemption<F: FnOnce()>(self: &Arc<Self>, f: F) {
        self.disable_preemtion();
        f();
        self.enable_preemtion();
    }

    pub async fn context(self: &Arc<Self>) -> Context {
        struct RunnableChecker {
            thread: Arc<Thread>,
        }

        impl Future for RunnableChecker {
            type Output = Context;

            fn poll(self: Pin<&mut Self>, cx: &mut PollContext) -> Poll<Self::Output> {
                match self.thread.state() {
                    ThreadState::Running => {
                        if self
                            .thread
                            .inner
                            .lock_irqsave()
                            .check_clear_flags(ThreadFlag::NeedResched.into())
                            == ThreadFlag::NeedResched.into()
                        {
                            cx.waker().wake_by_ref();
                            return Poll::Pending;
                        } else {
                            Poll::Ready(self.thread.inner.lock_irqsave().take_context().unwrap())
                        }
                    }
                    ThreadState::Sleeping => Poll::Pending,
                    _ => todo!("{:?}", self.thread.state()),
                }
            }
        }

        RunnableChecker {
            thread: self.clone(),
        }
        .await
    }

    pub fn wake_pending(self: &Arc<Self>) -> bool {
        self.inner
            .lock_irqsave()
            .check_clear_flags(ThreadFlag::WakePending.into())
            == ThreadFlag::WakePending.into()
    }

    pub fn update_context(self: &Arc<Self>, ctx: Context) {
        let mut inner = self.inner.lock_irqsave();

        inner.set_context(ctx)
    }

    pub fn tick(self: &Arc<Thread>) {
        if self.se().tick() && self.is_preemtion_enabled() {
            self.request_resched();
        }
    }

    pub fn self_yield() {
        crate::sched::current().request_resched();
    }

    pub fn state(self: &Arc<Thread>) -> ThreadState {
        self.state.load(Ordering::Relaxed).try_into().unwrap()
    }

    pub async fn exit(self: Arc<Thread>) {
        assert!(self.state() == ThreadState::Dying);

        let stack = {
            let inner = self.inner.lock_irqsave();

            // This should drop the reference counter to 1 (self)
            self.task().remove_thread(self.id());

            // Now thread is dead
            self.set_state(ThreadState::Dead);

            inner.stack
        };

        kernel_task()
            .vms()
            .vm_free(stack.start(), stack.size)
            .await
            .unwrap();
    }

    pub fn se<'a>(self: &'a Arc<Self>) -> SpinlockGuard<'a, SchedEntity> {
        self.se.lock_irqsave()
    }

    pub async fn sleep_for(dl: Duration) -> Result<(), ErrorType> {
        use crate::sched::timer::{set_timer, time_since_start};

        struct Sleep {
            dl: Duration,
            diff: Duration,
            polled: bool,
        }

        impl Future for Sleep {
            type Output = Result<(), ErrorType>;

            fn poll(mut self: Pin<&mut Self>, cx: &mut PollContext) -> Poll<Self::Output> {
                let waker = cx.waker().clone();

                if time_since_start() >= self.dl {
                    Poll::Ready(Ok(()))
                } else if !self.polled {
                    set_timer(
                        self.diff,
                        alloc::boxed::Box::try_new(move || waker.wake_by_ref())
                            .map_err(|_| ErrorType::NoMemory)?,
                    );

                    self.polled = true;
                    Poll::Pending
                } else {
                    Poll::Pending
                }
            }
        }

        Sleep {
            dl: time_since_start() + dl,
            diff: dl,
            polled: false,
        }
        .await
    }
}
