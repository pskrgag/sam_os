use crate::drivers::timer::{SystemTimer, SYSTEM_TIMER};
use crate::sync::Spinlock;
use alloc::boxed::Box;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicU64, Ordering};
use core::time::Duration;
use intrusive_collections::{intrusive_adapter, LinkedList, LinkedListAtomicLink};

pub struct Timer {
    link: LinkedListAtomicLink,
    deadline: AtomicU64, // In nanoseconds
    cb: Box<dyn Fn() + Send + Sync>,
}

impl Timer {
    pub fn new(duration: Duration, cb: Box<dyn Fn() + Send + Sync>) -> Option<Arc<Self>> {
        Arc::try_new(Timer {
            link: LinkedListAtomicLink::new(),
            deadline: AtomicU64::new((SYSTEM_TIMER.since_start() + duration).as_nanos() as _),
            cb,
        })
        .ok()
    }

    pub fn set_duration(&self, duration: Duration) {
        assert!(!self.link.is_linked());

        self.deadline.store(
            (SYSTEM_TIMER.since_start() + duration).as_nanos() as _,
            Ordering::Relaxed,
        );
    }

    pub fn deadline(&self) -> Duration {
        Duration::from_nanos(self.deadline.load(Ordering::Relaxed))
    }

    pub fn cancel(self: &Arc<Self>) {
        TIMER_QUEUE.lock_irqsave().cancel(self)
    }
}

intrusive_adapter!(
    TimerAdapter = Arc<Timer>: Timer {
        link => LinkedListAtomicLink
    }
);

impl PartialEq for Timer {
    fn eq(&self, other: &Self) -> bool {
        self.deadline().eq(&other.deadline())
    }
}

impl PartialOrd for Timer {
    fn partial_cmp(&self, other: &Self) -> Option<core::cmp::Ordering> {
        self.deadline().partial_cmp(&other.deadline())
    }
}

pub struct TimerQueue {
    queue: LinkedList<TimerAdapter>,
}

static TIMER_QUEUE: Spinlock<TimerQueue> = Spinlock::new(TimerQueue::new());

impl TimerQueue {
    const fn new() -> Self {
        Self {
            queue: LinkedList::new(TimerAdapter::new()),
        }
    }

    fn insert(&mut self, t: Arc<Timer>) {
        let current_time = SYSTEM_TIMER.since_start();

        // TODO: we need to add some slack here. Inserting a timer whose timeout will come in
        // say next 5us is not reasonable at all. For now let's keep it that way.
        if current_time > t.deadline() {
            (t.cb)();
            return;
        }

        let mut cursor = self.queue.cursor_mut();
        let mut pos = 0;
        let deadline = t.deadline() - current_time;

        cursor.move_next();

        while let Some(cur) = cursor.get() && cur < &t {
            cursor.move_next();
            pos += 1;
        }

        cursor.insert_after(t.clone());

        if pos == 0 {
            SYSTEM_TIMER.reprogram(deadline);
        }
    }

    fn cancel(&mut self, timer: &Arc<Timer>) {
        // Safe to check, since queue is locked
        if !timer.link.is_linked() {
            return;
        }

        unsafe { self.queue.cursor_mut_from_ptr(Arc::as_ptr(timer)).remove() };
    }

    pub fn set_timer(&mut self, timer: Arc<Timer>) {
        self.insert(timer);
    }

    pub fn on_sched_tick(&mut self) -> Option<Duration> {
        let current_time = SYSTEM_TIMER.since_start();
        let mut cursor = self.queue.cursor_mut();

        cursor.move_next();

        while let Some(cur) = cursor.get() && cur.deadline() <= current_time {
            // SAFETY: cursor points to element because of while check
            let cur = unsafe { cursor.remove().unwrap_unchecked() };

            (cur.cb)();
        }

        cursor.get().map(|x| x.deadline() - current_time)
    }
}

pub fn time_since_start() -> Duration {
    use crate::drivers::timer::SystemTimer;

    crate::arch::timer::SYSTEM_TIMER.since_start()
}

pub fn set_timer(timer: Arc<Timer>) {
    TIMER_QUEUE.lock_irqsave().set_timer(timer)
}

pub fn sched_tick() {
    SYSTEM_TIMER.stop();

    if let Some(next) = TIMER_QUEUE.lock_irqsave().on_sched_tick() {
        SYSTEM_TIMER.reprogram(next);
    }
}
