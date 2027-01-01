use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, bounded};

use super::hide_console_window;
use super::program::find_program;
use super::running_programs::Running;

/// How long a program may go on after its input was closed.
pub const TIME_TO_EXIT: Duration = Duration::from_secs(2);
const TIME_TO_READ_ERRORS: Duration = Duration::from_millis(500);
const REMEMBERED_ERROR_LINES: usize = 3;

/// Starts a program of an extension. Tests replace this to talk to one in the same process.
pub type Launch = Box<dyn Fn() -> Result<Launched, String> + Send>;

pub struct Launched {
    pub input: Box<dyn Write + Send>,
    pub output: Box<dyn Read + Send>,
    pub process: Option<RunningProcess>,
}

pub struct RunningProcess {
    child: Child,
    last_errors: Arc<Mutex<VecDeque<String>>>,
    /// Disconnects once all errors have been read.
    errors_end: Receiver<()>,
    _running: Running,
}

impl RunningProcess {
    /// The last lines that the program has written about its problems before it ended.
    pub fn last_errors(&self) -> String {
        let _ = self.errors_end.recv_timeout(TIME_TO_READ_ERRORS);
        let lines = self.last_errors.lock().unwrap_or_else(PoisonError::into_inner);
        lines.iter().map(String::as_str).collect::<Vec<_>>().join(" ")
    }

    /// Gives the program time to end by itself after its input was closed.
    pub fn wait_or_kill(&mut self) {
        let started = Instant::now();
        while started.elapsed() < TIME_TO_EXIT {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The kind says what the program is in messages, for example `language server`.
pub fn launch_program(
    kind: &str,
    command_name: &str,
    arguments: &[String],
    environment: &HashMap<String, String>,
    extension_folder: &Path,
) -> Result<Launched, String> {
    let program = find_program(command_name, extension_folder)
        .ok_or_else(|| format!("The {kind} {command_name} is not installed."))?;
    let mut command = Command::new(program);
    command
        .args(arguments)
        .envs(environment)
        // Not the open folder: Windows would look for further programs there first.
        .current_dir(extension_folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    hide_console_window(&mut command);
    let mut child = command
        .spawn()
        .map_err(|error| format!("The {kind} {command_name} could not be started: {error}"))?;
    let (Some(input), Some(output), Some(errors)) = (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        return Err(format!("The {kind} {command_name} could not be connected."));
    };
    let last_errors = Arc::new(Mutex::new(VecDeque::new()));
    let collected = Arc::clone(&last_errors);
    let (errors_reader, errors_end) = bounded(0);
    thread::spawn(move || {
        collect_last_lines(errors, &collected);
        drop(errors_reader);
    });
    Ok(Launched {
        input: Box::new(input),
        output: Box::new(output),
        process: Some(RunningProcess { child, last_errors, errors_end, _running: Running::new() }),
    })
}

/// Reads everything, because a program would stop once the pipe is full.
fn collect_last_lines(errors: impl Read, last_lines: &Mutex<VecDeque<String>>) {
    for line in BufReader::new(errors).split(b'\n') {
        let Ok(line) = line else {
            return;
        };
        let line = String::from_utf8_lossy(&line).trim().to_owned();
        if line.is_empty() {
            continue;
        }
        let mut lines = last_lines.lock().unwrap_or_else(PoisonError::into_inner);
        lines.push_back(line);
        if lines.len() > REMEMBERED_ERROR_LINES {
            lines.pop_front();
        }
    }
}
