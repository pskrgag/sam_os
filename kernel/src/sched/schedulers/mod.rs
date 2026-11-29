//! Scheduler classes implementation

use crate::tasks::thread::Thread;
use alloc::sync::Arc;

pub mod fair;

pub enum SchedEntity {
    Fair(fair::FairEntity),
}

impl SchedEntity {
    pub fn tick(&self) -> bool {
        match self {
            Self::Fair(fair) => fair.tick(),
        }
    }
}

pub trait Scheduler {
    /// Adds task to the scheduler
    fn insert(&self, thread: Arc<Thread>);

    /// Removes thread from the scheduler
    fn remove(&self, thread: Arc<Thread>);

    /// Picks new thread to run next
    fn pick(&self) -> Option<Arc<Thread>>;

    /// Accounts task runtime
    fn put_prev_task(&self, task: &Arc<Thread>);
}
