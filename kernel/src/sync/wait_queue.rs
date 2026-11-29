use super::Spinlock;
use adt::Vec;
use alloc::collections::LinkedList;
use core::future::Future;
use core::pin::Pin;
use core::task::{Context, Poll, Waker};
use rtl::error::ErrorType;

// TODO: move this to lock-free queue. Allocating memory under spinlock is bad idea
pub struct WaitQueue<T> {
    data: Spinlock<LinkedList<T>>,
    waiters: Spinlock<Vec<Waker>>,
}

impl<T> WaitQueue<T> {
    pub const fn new() -> Self {
        Self {
            data: Spinlock::new(LinkedList::new()),
            waiters: Spinlock::new(Vec::new()),
        }
    }

    pub fn produce(&self, data: T) {
        self.data.lock().push_back(data);

        if let Some(waiter) = self.waiters.lock().pop() {
            waiter.wake();
        }
    }

    pub fn append(&self, data: &mut LinkedList<T>) {
        let count = data.len();
        self.data.lock().append(data);

        for _ in 0..count {
            if let Some(waiter) = self.waiters.lock().pop() {
                waiter.wake();
            } else {
                break;
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.data.lock().is_empty()
    }

    pub fn take_all(&self) -> LinkedList<T> {
        core::mem::take(&mut *self.data.lock())
    }

    pub fn try_consume(&self) -> Option<T> {
        self.data.lock().pop_front()
    }

    pub async fn consume(&self) -> Result<T, ErrorType> {
        struct ConsumeFuture<'a, T> {
            wq: &'a WaitQueue<T>,
        }

        impl<'a, T> Future for ConsumeFuture<'a, T> {
            type Output = Result<T, ErrorType>;

            fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
                let mut data = self.wq.data.lock();

                if let Some(elem) = data.pop_front() {
                    Poll::Ready(Ok(elem))
                } else {
                    self.wq.waiters.lock().try_push(cx.waker().clone())?;
                    Poll::Pending
                }
            }
        }

        ConsumeFuture { wq: self }.await
    }
}
