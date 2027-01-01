use std::sync::mpsc;
use std::thread;

pub(super) struct IdleInhibitor(Option<mpsc::Sender<()>>);

impl IdleInhibitor {
    pub(super) fn start() -> Self {
        Self::acquire(|| {
            keepawake::Builder::default().app_name("RocketVibe").reason("Teams call").idle(true).create().ok()
        })
    }

    fn acquire<T>(request: impl FnOnce() -> Option<T> + Send + 'static) -> Self {
        let (end, ended) = mpsc::channel::<()>();
        // Windows ties the request to its thread. Linux may block on the system bus.
        let worker = thread::Builder::new().name("teams-idle".into()).spawn(move || {
            if let Some(_hold) = request() {
                let _ = ended.recv();
            }
        });
        Self(worker.ok().map(|_| end))
    }

    pub(super) fn release(&mut self) {
        self.0 = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    struct Request(mpsc::Sender<thread::ThreadId>);

    impl Drop for Request {
        fn drop(&mut self) {
            self.0.send(thread::current().id()).unwrap();
        }
    }

    #[test]
    fn release_and_task_cancellation_restore_idle_sleep_on_the_requesting_thread() {
        for cancelled in [false, true] {
            let (send, events) = mpsc::channel();
            let mut awake = IdleInhibitor::acquire(move || {
                send.send(thread::current().id()).unwrap();
                Some(Request(send))
            });
            let received = || events.recv_timeout(Duration::from_secs(3)).unwrap();
            let owner = received();
            assert_ne!(owner, thread::current().id());
            assert!(events.try_recv().is_err());
            if cancelled {
                drop(awake);
            } else {
                awake.release();
            }
            assert_eq!(received(), owner);
        }
    }
}
