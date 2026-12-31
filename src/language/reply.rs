use crossbeam_channel::{Receiver, Sender, TryRecvError, bounded};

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

    /// `None` as long as the language server is busy.
    pub fn poll(&self) -> Option<Result<T, String>> {
        match self.receiver.try_recv() {
            Ok(answer) => Some(answer),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("The language server did not answer.".to_owned())),
        }
    }
}
