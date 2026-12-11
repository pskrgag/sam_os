/// Async condition variable
use super::mutex::MutexGuard;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::future::Future;
use core::pin::Pin;
use core::sync::atomic::{AtomicUsize, Ordering};
use core::task::{Context, Poll, Waker};
use rtl::error::ErrorType;

type Waiter = Arc<(usize, Waker)>;

#[derive(Default)]
pub struct Condvar {
    generation: AtomicUsize,
    waiters: spin::Mutex<Vec<Waiter>>,
}

struct CondFuture<'a> {
    cv: &'a Condvar,
    generation: usize,
    waiter: Option<Waiter>,
}

impl Future for CondFuture<'_> {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let new = Arc::new((self.generation.into(), cx.waker().clone()));
        let mut waiters = self.cv.waiters.lock();

        if self.generation == self.cv.generation.load(Ordering::Relaxed) {
            if self.waiter.is_none() {
                waiters.push(new.clone());
                self.as_mut().waiter = Some(new);
            }
            Poll::Pending
        } else {
            Poll::Ready(())
        }
    }
}

impl Condvar {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn wait<'b, 'a, F, T>(
        &'b self,
        guard: MutexGuard<'a, T>,
        f: F,
    ) -> Result<MutexGuard<'a, T>, ErrorType>
    where
        F: Fn(&T) -> bool,
    {
        let mutex = guard.mutex;
        let mut guard = guard;

        loop {
            if f(&*guard) {
                break Ok(guard);
            }

            let generation = self.generation.load(Ordering::Relaxed);
            drop(guard);

            CondFuture {
                generation,
                cv: self,
                waiter: None,
            }
            .await;

            guard = mutex.lock().await?;
        }
    }

    pub fn notify_one(&self) {
        let old = self.generation.fetch_add(1, Ordering::Relaxed);
        let mut waiters = self.waiters.lock();

        if let Some(index) = waiters.iter().position(|x| x.0 < old) {
            let v = waiters.remove(index);

            v.1.clone().wake();
        }
    }

    pub fn notify_all(&self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
        let mut waiters = self.waiters.lock();

        for i in waiters.drain(..) {
            i.1.clone().wake();
        }
    }
}
