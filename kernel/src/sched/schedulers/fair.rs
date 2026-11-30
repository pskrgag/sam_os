//! Fair scheduler

use super::{SchedEntity, Scheduler};
use crate::sched::current::get_current;
use crate::sched::timer::Timer;
use crate::sched::timer::{set_timer, time_since_start};
use crate::sync::spinlock::Spinlock;
use crate::sync::spinlock::SpinlockGuard;
use crate::tasks::thread::Thread;
use alloc::boxed::Box;
use alloc::collections::BTreeSet;
use alloc::sync::Arc;
use core::cell::LazyCell;
use core::time::Duration;

const SCHED_LATENCY: Duration = Duration::from_millis(6);

pub struct FairEntity {
    priority: u8,
    vrutnime: usize,
    last_start_time: Option<Duration>,
}

impl FairEntity {
    pub fn new(priority: u8) -> Self {
        Self {
            priority,
            vrutnime: 0,
            last_start_time: None,
        }
    }
}

#[derive(Default)]
struct FairInner {
    queue: BTreeSet<ThreadContext>,
    total_weight: usize,
}

pub struct FairScheduler {
    inner: Spinlock<FairInner>,
}

impl FairInner {
    fn min_vruntime(&self) -> usize {
        self.queue.first().map(|x| x.se().vrutnime).unwrap_or(0)
    }
}

impl FairScheduler {
    pub fn new() -> Self {
        Self {
            inner: Spinlock::new(FairInner::default()),
        }
    }

    fn insert(&self, thread: Arc<Thread>) {
        thread.init_waker(|thread| {
            FAIR.insert(thread);
        });

        let mut inner = self.inner.lock_irqsave();
        let context = ThreadContext(thread);
        let mut se = context.se();

        inner.total_weight += se.priority as usize;
        se.vrutnime = inner.min_vruntime().max(se.vrutnime);

        drop(se);
        inner.queue.insert(context);
    }

    fn account_runtime(&self, thread: &Arc<Thread>) {
        let mut thread_se = thread.se();
        let SchedEntity::Fair(se) = &mut *thread_se;
        let now = time_since_start();

        if let Some(last_start_time) = se.last_start_time.take() {
            let diff = now - last_start_time;

            se.vrutnime += diff.as_nanos() as usize * 16 / se.priority as usize;
        }
    }

    fn pick(&self) -> Option<Arc<Thread>> {
        let mut inner = self.inner.lock_irqsave();
        let thread = inner.queue.pop_first();

        TIMER.per_cpu_var_get().cancel();

        if let Some(ref thread) = thread {
            let mut se = thread.se();
            let slice = (SCHED_LATENCY * se.priority as u32) / inner.total_weight as u32;

            se.last_start_time = Some(time_since_start());
            inner.total_weight -= se.priority as usize;

            // Update the timer
            let timer = TIMER.per_cpu_var_get();
            timer.set_duration(slice);
            set_timer((*timer).clone());
        }

        thread.map(|x| x.0)
    }
}

pub struct Fair;

impl Scheduler for Fair {
    fn insert(&self, thread: Arc<Thread>) {
        FAIR_QUEUE.per_cpu_var_get().insert(thread);
    }

    fn put_prev_task(&self, thread: &Arc<Thread>) {
        FAIR_QUEUE.per_cpu_var_get().account_runtime(thread);
    }

    fn remove(&self, _thread: Arc<Thread>) {
        todo!()
    }

    fn pick(&self) -> Option<Arc<Thread>> {
        FAIR_QUEUE.per_cpu_var_get().pick()
    }
}

/// Global multiplexer to per-cpu runqueue
pub(crate) static FAIR: Fair = Fair {};

percpu_global!(
    /// Per-cpu runquque
    static FAIR_QUEUE: LazyCell<FairScheduler> = LazyCell::new(FairScheduler::new);
);

percpu_global!(
    /// Per-cpu timer object
    static TIMER: LazyCell<Arc<Timer>> = LazyCell::new(|| {
        Timer::new(
            Duration::from_micros(0),
            Box::new(|| {
                get_current().request_resched();
            }),
        )
        .unwrap()
    });
);

struct ThreadContext(Arc<Thread>);

impl ThreadContext {
    pub fn se<'a>(&'a self) -> SpinlockGuard<'a, FairEntity> {
        let se = self.0.se();

        SpinlockGuard::map(se, |x| {
            let SchedEntity::Fair(fair) = &mut *x;

            fair
        })
    }
}

impl PartialOrd for ThreadContext {
    fn partial_cmp(&self, other: &ThreadContext) -> Option<core::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for ThreadContext {
    fn eq(&self, other: &ThreadContext) -> bool {
        self.cmp(other) == core::cmp::Ordering::Equal
    }
}

impl Eq for ThreadContext {}

impl Ord for ThreadContext {
    fn cmp(&self, other: &Self) -> core::cmp::Ordering {
        let (self_vr, self_id) = {
            let fair = self.se();

            (fair.vrutnime, self.0.id())
        };
        let (other_vr, other_id) = {
            let fair = other.se();

            (fair.vrutnime, other.0.id())
        };

        (self_vr, self_id).cmp(&(other_vr, other_id))
    }
}
