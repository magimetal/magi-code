use super::*;

pub(crate) struct TerminalInputBridge {
    pub(crate) receiver: Receiver<crossterm::event::Event>,
    shutdown: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl TerminalInputBridge {
    pub(crate) fn spawn() -> Self {
        let (sender, receiver) = bounded::<crossterm::event::Event>(1024);
        let shutdown = Arc::new(AtomicBool::new(false));
        let thread_shutdown = Arc::clone(&shutdown);
        let handle = thread::spawn(move || {
            while !thread_shutdown.load(Ordering::SeqCst) {
                match crossterm::event::poll(Duration::from_millis(10)) {
                    Ok(true) => match crossterm::event::read() {
                        Ok(event) => match sender.try_send(event) {
                            Ok(()) | Err(crossbeam_channel::TrySendError::Full(_)) => {}
                            Err(crossbeam_channel::TrySendError::Disconnected(_)) => break,
                        },
                        Err(_) => break,
                    },
                    Ok(false) => {}
                    Err(_) => break,
                }
            }
        });
        Self {
            receiver,
            shutdown,
            handle: Some(handle),
        }
    }
}

impl Drop for TerminalInputBridge {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}
