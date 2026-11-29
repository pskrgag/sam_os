use super::thread::Thread;
use crate::sync::wait_queue::WaitQueue;
use crate::tasks::task::kernel_task;
use alloc::sync::Arc;

static QUEUE: WaitQueue<Arc<Thread>> = WaitQueue::new();

async fn reaper() {
    loop {
        let thread = QUEUE.consume().await.unwrap();

        thread.exit().await;
    }
}

pub fn push_thread(thread: Arc<Thread>) {
    QUEUE.produce(thread);
}

pub async fn init_reaper() {
    kernel_task().start_kernel_thread(reaper()).await.unwrap()
}
