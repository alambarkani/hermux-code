use std::time::Instant;

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, TryRecvError, bounded};

const NO_ANSWER: &str = "The language server did not answer.";

/// Where a language server sends its answer, or a message that explains why there is none.
pub struct Reply<T> {
    sender: Sender<Result<T, String>>,
    wake: Box<dyn Fn() + Send>,
}

impl<T> Reply<T> {
    pub fn send(self, answer: Result<T, String>) {
        // Nobody listens any more once the request has been cancelled.
        let _ = self.sender.send(answer);
        (self.wake)();
    }
}

pub struct Pending<T> {
    receiver: Receiver<Result<T, String>>,
}

impl<T> Pending<T> {
    /// `wake` runs when the answer has arrived.
    pub fn new(wake: impl Fn() + Send + 'static) -> (Reply<T>, Self) {
        let (sender, receiver) = bounded(1);
        let reply = Reply { sender, wake: Box::new(wake) };
        (reply, Self { receiver })
    }

    pub fn wait(&self) -> Result<T, String> {
        self.receiver.recv().unwrap_or_else(|_| Err(NO_ANSWER.to_owned()))
    }

    /// `None` if the language server is still busy by then.
    pub fn wait_until(&self, deadline: Instant) -> Option<Result<T, String>> {
        match self.receiver.recv_deadline(deadline) {
            Ok(answer) => Some(answer),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => Some(Err(NO_ANSWER.to_owned())),
        }
    }

    /// `None` as long as the language server is busy.
    pub fn poll(&self) -> Option<Result<T, String>> {
        match self.receiver.try_recv() {
            Ok(answer) => Some(answer),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(NO_ANSWER.to_owned())),
        }
    }
}
