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
