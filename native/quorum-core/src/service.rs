//! Request/reply transport to the transitional Node adapter over private stdio.
use serde_json::{Value, json};
use std::collections::HashMap;
use std::future::Future;
use std::io::{self, BufRead, BufReader, Write};
use std::pin::Pin;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
    mpsc,
};
use std::task::{Context, Poll, Waker};
use std::thread;
use std::time::{Duration, Instant};

const STREAM_BUFFER_CAPACITY: usize = 64 * 1024;
const DEFAULT_CALL_TIMEOUT: Duration = Duration::from_secs(120);
const SHUTDOWN_GRACE_PERIOD: Duration = Duration::from_secs(2);

type Reply = Result<Value, String>;

struct AsyncReplySlot {
    reply: Option<Reply>,
    waker: Option<Waker>,
}

enum ReplyWaiter {
    Sync(mpsc::Sender<Reply>),
    Async(Arc<Mutex<AsyncReplySlot>>),
}

impl ReplyWaiter {
    fn deliver(self, reply: Reply) {
        match self {
            Self::Sync(sender) => {
                let _ = sender.send(reply);
            }
            Self::Async(slot) => {
                let waker = {
                    let Ok(mut guard) = slot.lock() else {
                        return;
                    };
                    guard.reply = Some(reply);
                    guard.waker.take()
                };
                if let Some(waker) = waker {
                    waker.wake();
                }
            }
        }
    }
}

type Pending = Arc<Mutex<Option<HashMap<u64, ReplyWaiter>>>>;

/// Cancellation-safe future awaiting a JSON-RPC reply without pinning an executor thread.
pub struct ServiceCallFuture {
    id: Option<u64>,
    pending: Pending,
    slot: Arc<Mutex<AsyncReplySlot>>,
}

impl Future for ServiceCallFuture {
    type Output = Reply;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let result = {
            let Ok(mut guard) = self.slot.lock() else {
                return Poll::Ready(Err("Quorum service reply lock poisoned".to_owned()));
            };
            if let Some(reply) = guard.reply.take() {
                Some(reply)
            } else {
                guard.waker = Some(cx.waker().clone());
                None
            }
        };
        if let Some(reply) = result {
            self.id = None;
            return Poll::Ready(reply);
        }
        Poll::Pending
    }
}

impl Drop for ServiceCallFuture {
    fn drop(&mut self) {
        let Some(id) = self.id.take() else {
            return;
        };
        if let Ok(mut guard) = self.pending.lock()
            && let Some(map) = guard.as_mut()
        {
            map.remove(&id);
        }
    }
}

pub struct Service {
    input: Mutex<Option<ChildStdin>>,
    child: Option<Child>,
    next_id: AtomicU64,
    pending: Pending,
}

impl Service {
    pub fn spawn(
        command: &mut Command,
        event: impl Fn(Value) + Send + 'static,
    ) -> io::Result<Self> {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let input = child
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("Missing service stdin"))?;
        let output = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("Missing service stdout"))?;
        let pending: Pending = Arc::new(Mutex::new(Some(HashMap::new())));
        let responses = pending.clone();
        thread::spawn(move || {
            let mut reader = BufReader::with_capacity(STREAM_BUFFER_CAPACITY, output);
            let mut line = String::with_capacity(4096);
            loop {
                line.clear();
                let Ok(read) = reader.read_line(&mut line) else {
                    break;
                };
                if read == 0 {
                    break;
                }
                let trimmed = line.trim_end_matches(['\r', '\n']);
                if trimmed.is_empty() {
                    continue;
                }
                let Ok(mut frame) = serde_json::from_str::<Value>(trimmed) else {
                    continue;
                };
                if frame["channel"].is_string() {
                    event(frame);
                    continue;
                }
                let Some(id) = frame["id"].as_u64() else {
                    continue;
                };
                let waiter = responses
                    .lock()
                    .ok()
                    .and_then(|mut p| p.as_mut()?.remove(&id));
                if let Some(waiter) = waiter {
                    let reply = if let Some(message) = frame["error"].as_str() {
                        Err(message.to_owned())
                    } else {
                        let result = frame
                            .as_object_mut()
                            .and_then(|obj| obj.remove("result"))
                            .unwrap_or(Value::Null);
                        Ok(result)
                    };
                    waiter.deliver(reply);
                }
            }
            let remaining = responses.lock().ok().and_then(|mut map| map.take());
            if let Some(map) = remaining {
                for (_, waiter) in map {
                    waiter.deliver(Err("Quorum service disconnected".to_owned()));
                }
            }
        });
        Ok(Self {
            input: Mutex::new(Some(input)),
            child: Some(child),
            next_id: AtomicU64::new(1),
            pending,
        })
    }

    pub fn call(&self, channel: &str, args: &[Value]) -> Reply {
        self.call_with_timeout(channel, args, DEFAULT_CALL_TIMEOUT)
    }

    pub fn call_with_timeout(&self, channel: &str, args: &[Value], timeout: Duration) -> Reply {
        let (sender, receiver) = mpsc::channel();
        let id = self.send_request(channel, args, ReplyWaiter::Sync(sender))?;
        match receiver.recv_timeout(timeout) {
            Ok(reply) => reply,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if let Ok(mut guard) = self.pending.lock()
                    && let Some(map) = guard.as_mut()
                {
                    map.remove(&id);
                }
                Err(format!(
                    "Quorum-Service Timeout nach {}s ({channel})",
                    timeout.as_secs()
                ))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                Err("Quorum service disconnected".to_owned())
            }
        }
    }

    /// Dispatches a JSON-RPC call and returns a future resolved directly by the stdout reader thread.
    pub fn call_async(&self, channel: &str, args: &[Value]) -> ServiceCallFuture {
        let slot = Arc::new(Mutex::new(AsyncReplySlot {
            reply: None,
            waker: None,
        }));
        match self.send_request(channel, args, ReplyWaiter::Async(Arc::clone(&slot))) {
            Ok(id) => ServiceCallFuture {
                id: Some(id),
                pending: Arc::clone(&self.pending),
                slot,
            },
            Err(error) => {
                if let Ok(mut guard) = slot.lock() {
                    guard.reply = Some(Err(error));
                }
                ServiceCallFuture {
                    id: None,
                    pending: Arc::clone(&self.pending),
                    slot,
                }
            }
        }
    }

    fn send_request(
        &self,
        channel: &str,
        args: &[Value],
        waiter: ReplyWaiter,
    ) -> Result<u64, String> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let mut bytes = serde_json::to_vec(&json!({ "id": id, "channel": channel, "args": args }))
            .map_err(|e| e.to_string())?;
        bytes.push(b'\n');
        self.pending
            .lock()
            .map_err(|e| e.to_string())?
            .as_mut()
            .ok_or("Quorum service closed")?
            .insert(id, waiter);
        let write_res = self
            .input
            .lock()
            .map_err(|e| e.to_string())?
            .as_mut()
            .ok_or("Quorum service closed")?
            .write_all(&bytes);
        if let Err(error) = write_res {
            if let Ok(mut guard) = self.pending.lock()
                && let Some(map) = guard.as_mut()
            {
                map.remove(&id);
            }
            return Err(error.to_string());
        }
        Ok(id)
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        if let Ok(input) = self.input.get_mut() {
            input.take();
        }
        if let Some(mut child) = self.child.take() {
            thread::spawn(move || {
                let deadline = Instant::now() + SHUTDOWN_GRACE_PERIOD;
                loop {
                    match child.try_wait() {
                        Ok(Some(_)) | Err(_) => return,
                        Ok(None) if Instant::now() >= deadline => {
                            let _ = child.kill();
                            let _ = child.wait();
                            return;
                        }
                        Ok(None) => thread::sleep(Duration::from_millis(25)),
                    }
                }
            });
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use std::task::Wake;

    struct FlagWaker(AtomicBool);

    impl Wake for FlagWaker {
        fn wake(self: Arc<Self>) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    #[test]
    fn async_call_future_wakes_on_delivery_and_cleans_up_on_drop() {
        let pending: Pending = Arc::new(Mutex::new(Some(HashMap::new())));
        let slot = Arc::new(Mutex::new(AsyncReplySlot {
            reply: None,
            waker: None,
        }));
        pending
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .insert(7, ReplyWaiter::Async(Arc::clone(&slot)));

        let mut fut = Box::pin(ServiceCallFuture {
            id: Some(7),
            pending: Arc::clone(&pending),
            slot: Arc::clone(&slot),
        });
        let flag = Arc::new(FlagWaker(AtomicBool::new(false)));
        let waker = Waker::from(Arc::clone(&flag));
        let mut cx = Context::from_waker(&waker);

        assert!(matches!(fut.as_mut().poll(&mut cx), Poll::Pending));
        assert!(!flag.0.load(Ordering::SeqCst));

        let waiter = pending
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .remove(&7)
            .unwrap();
        waiter.deliver(Ok(json!({ "ok": true })));
        assert!(flag.0.load(Ordering::SeqCst));
        assert_eq!(
            fut.as_mut().poll(&mut cx),
            Poll::Ready(Ok(json!({ "ok": true })))
        );

        // Dropping an uncompleted future removes its pending entry cleanly.
        let slot2 = Arc::new(Mutex::new(AsyncReplySlot {
            reply: None,
            waker: None,
        }));
        pending
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .insert(9, ReplyWaiter::Async(Arc::clone(&slot2)));
        let cancelled = ServiceCallFuture {
            id: Some(9),
            pending: Arc::clone(&pending),
            slot: slot2,
        };
        drop(cancelled);
        assert!(!pending.lock().unwrap().as_ref().unwrap().contains_key(&9));
    }
}
