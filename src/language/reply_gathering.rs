use std::thread;
use std::time::{Duration, Instant};

use super::reply::{Pending, Reply};

/// How long a useful answer of a supplement waits for the main server, which can be busy for
/// minutes while it loads a project.
const PATIENCE: Duration = Duration::from_secs(2);

/// What several servers have answered to the same question.
pub struct Answers<T> {
    /// `None` if the main server took too long.
    pub main: Option<Result<T, String>>,
    /// Without those that failed.
    pub supplements: Vec<(usize, T)>,
}

/// Waits for the answers of all servers on a thread of its own, and sends what `combine` makes of them.
pub fn gather<T: Send + 'static>(
    main: Pending<T>,
    supplements: Vec<(usize, Pending<T>)>,
    is_useful: fn(&T) -> bool,
    combine: fn(Answers<T>) -> Result<T, String>,
    reply: Reply<T>,
) {
    thread::spawn(move || {
        let deadline = Instant::now() + PATIENCE;
        let answers = supplements.into_iter().filter_map(|(server, pending)| {
            let answer = pending.wait_until(deadline)?.ok()?;
            Some((server, answer))
        });
        let supplements: Vec<(usize, T)> = answers.collect();
        let has_something = supplements.iter().any(|(_, answer)| is_useful(answer));
        let main = if has_something { main.wait_until(deadline) } else { Some(main.wait()) };
        reply.send(combine(Answers { main, supplements }));
    });
}
