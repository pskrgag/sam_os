use alloc::vec::Vec;
use core::future::Future;
use core::ops::{Deref, DerefMut};
use core::pin::Pin;
use core::task::{Context, Poll, Waker};
use rtl::error::ErrorType;

struct State<T> {
    value: Option<T>,
    waiters: Vec<(usize, Waker)>,
    next: usize,
}

/// Async mutex for state held across RPC awaits.
pub struct Mutex<T> {
    state: spin::Mutex<State<T>>,
}

pub struct MutexGuard<'a, T> {
    pub(crate) mutex: &'a Mutex<T>,
    value: Option<T>,
}

struct LockFuture<'a, T> {
    mutex: &'a Mutex<T>,
    id: Option<usize>,
}

impl<T> Mutex<T> {
    pub const fn new(value: T) -> Self {
        Self {
            state: spin::Mutex::new(State {
                value: Some(value),
                waiters: Vec::new(),
                next: 0,
            }),
        }
    }

    pub async fn lock(&self) -> Result<MutexGuard<'_, T>, ErrorType> {
        LockFuture {
            mutex: self,
            id: None,
        }
        .await
    }
}

impl<'a, T> Future for LockFuture<'a, T> {
    type Output = Result<MutexGuard<'a, T>, ErrorType>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let current = self.get_mut();
        let mut state = current.mutex.state.lock();

        if let Some(value) = state.value.take() {
            if let Some(id) = current.id.take() {
                state.waiters.retain(|entry| entry.0 != id);
            }

            return Poll::Ready(Ok(MutexGuard {
                mutex: current.mutex,
                value: Some(value),
            }));
        }

        let id = match current.id {
            Some(id) => id,
            None => {
                let id = state.next;

                state.next = state.next.checked_add(1).expect("Mutex waiter overflow");
                current.id = Some(id);
                id
            }
        };

        if let Some(entry) = state.waiters.iter_mut().find(|entry| entry.0 == id) {
            entry.1.clone_from(cx.waker());
        } else {
            state
                .waiters
                .try_reserve(1)
                .map_err(|_| ErrorType::NoMemory)?;
            state.waiters.push((id, cx.waker().clone()));
        }

        Poll::Pending
    }
}

impl<T> Drop for LockFuture<'_, T> {
    fn drop(&mut self) {
        if let Some(id) = self.id {
            self.mutex
                .state
                .lock()
                .waiters
                .retain(|entry| entry.0 != id);
        }
    }
}

impl<T> Deref for MutexGuard<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        self.value.as_ref().unwrap()
    }
}

impl<T> DerefMut for MutexGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        self.value.as_mut().unwrap()
    }
}

impl<T> MutexGuard<'_, T> {
    pub(crate) unsafe fn unlock(&mut self) {
        let waiters = {
            let mut state = self.mutex.state.lock();

            state.value = self.value.take();
            core::mem::take(&mut state.waiters)
        };

        for (_, waiter) in waiters {
            waiter.wake();
        }
    }
}

impl<T> Drop for MutexGuard<'_, T> {
    fn drop(&mut self) {
        unsafe {
            self.unlock();
        }
    }
}
