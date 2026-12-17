use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

struct QueueInner<T> {
    items: VecDeque<T>,
    waker: Option<Waker>,
    closed: bool,
}

pub struct EventSender<T> {
    inner: Arc<Mutex<QueueInner<T>>>,
}

impl<T> Clone for EventSender<T> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<T> EventSender<T> {
    pub fn send(&self, item: T) {
        let waker = {
            let Ok(mut guard) = self.inner.lock() else {
                return;
            };
            if guard.closed {
                return;
            }
            guard.items.push_back(item);
            guard.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

pub struct EventReceiver<T> {
    inner: Arc<Mutex<QueueInner<T>>>,
}

impl<T> EventReceiver<T> {
    pub fn recv_batch(&self) -> RecvBatchFuture<T> {
        RecvBatchFuture {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<T> Drop for EventReceiver<T> {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.closed = true;
            guard.waker = None;
        }
    }
}

pub struct RecvBatchFuture<T> {
    inner: Arc<Mutex<QueueInner<T>>>,
}

impl<T> Future for RecvBatchFuture<T> {
    type Output = Option<Vec<T>>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let Ok(mut guard) = self.inner.lock() else {
            return Poll::Ready(None);
        };
        if !guard.items.is_empty() {
            let batch: Vec<T> = guard.items.drain(..).collect();
            return Poll::Ready(Some(batch));
        }
        if guard.closed {
            return Poll::Ready(None);
        }
        guard.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

pub fn event_channel<T>() -> (EventSender<T>, EventReceiver<T>) {
    let inner = Arc::new(Mutex::new(QueueInner {
        items: VecDeque::new(),
        waker: None,
        closed: false,
    }));
    (
        EventSender {
            inner: Arc::clone(&inner),
        },
        EventReceiver { inner },
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::task::{Wake, Waker};

    struct FlagWaker(AtomicBool);

    impl Wake for FlagWaker {
        fn wake(self: Arc<Self>) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    #[test]
    fn wakes_pending_future_and_drains_batched_items() {
        let (tx, rx) = event_channel::<u32>();
        let flag = Arc::new(FlagWaker(AtomicBool::new(false)));
        let waker = Waker::from(Arc::clone(&flag));
        let mut cx = Context::from_waker(&waker);

        let mut fut = Box::pin(rx.recv_batch());
        assert!(matches!(fut.as_mut().poll(&mut cx), Poll::Pending));
        assert!(!flag.0.load(Ordering::SeqCst));

        tx.send(10);
        tx.send(20);
        assert!(flag.0.load(Ordering::SeqCst));

        let ready = fut.as_mut().poll(&mut cx);
        assert_eq!(ready, Poll::Ready(Some(vec![10, 20])));
    }
}
