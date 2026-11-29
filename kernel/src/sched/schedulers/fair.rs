//! Fair scheduler

use super::{SchedEntity, Scheduler};
use crate::sched::timer::time_since_start;
use crate::sync::spinlock::Spinlock;
use crate::sync::spinlock::SpinlockGuard;
use crate::tasks::thread::{Thread};
use alloc::collections::BTreeSet;
use alloc::sync::Arc;
use core::cell::LazyCell;
use core::time::Duration;

const SCHED_LATENCY: Duration = Duration::from_micros(6);

pub struct FairEntity {
    priority: u8,
    vrutnime: usize,
    last_start_time: Option<Duration>,
    slice_end: Option<Duration>,
}

impl FairEntity {
    pub fn new(priority: u8) -> Self {
        Self {
            priority,
            vrutnime: 0,
            last_start_time: None,
            slice_end: None,
        }
    }

    pub fn tick(&self) -> bool {
        if let Some(end) = self.slice_end {
            let now = time_since_start();

            end < now
        } else {
            false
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
        let now = time_since_start();

        inner.total_weight += se.priority as usize;
        se.vrutnime = inner.min_vruntime().max(se.vrutnime);

        se.slice_end =
            Some(now + SCHED_LATENCY * (se.priority as usize / inner.total_weight) as u32);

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

        if let Some(ref thread) = thread {
            let mut se = thread.se();

            se.last_start_time = Some(time_since_start());
            inner.total_weight -= se.priority as usize;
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
