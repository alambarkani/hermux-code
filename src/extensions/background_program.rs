//! Programs of extensions that run next to the editor and hear what is being worked on.

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;

use crossbeam_channel::{Receiver, Sender, unbounded};
use serde::Serialize;
use serde_json::{Value, json};

use crate::process::launcher::{Launch, Launched, RunningProcess, launch_program};

/// How an extension describes a background program.
#[derive(Clone, Debug)]
pub struct ProgramConfig {
    /// A program in the `PATH`, or a path inside of the extension's folder.
    pub command: String,
    pub arguments: Vec<String>,
    pub settings: Value,
    pub extension_folder: PathBuf,
}

/// What is being worked on.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Activity {
    pub folder: Option<String>,
    /// Missing for files that were never saved.
    pub file: Option<String>,
    /// As in the language picker, for example `Rust`.
    pub language: Option<String>,
}

enum Event {
    Activity(Activity),
    /// The program has closed its output, which happens when it ends.
    Ended,
    Stop,
}

/// All background programs of the installed extensions.
pub struct BackgroundPrograms {
    /// Dropping a sender would not be enough, so each program is told to stop.
    programs: Vec<Sender<Event>>,
    sent: Option<Activity>,
    failures: Receiver<String>,
}

impl Default for BackgroundPrograms {
    fn default() -> Self {
        Self::start(Vec::new(), || {})
    }
}

impl BackgroundPrograms {
    pub fn start(configs: Vec<ProgramConfig>, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let programs = configs.into_iter().map(|config| {
            let launched = config.clone();
            let launch: Launch = Box::new(move || {
                launch_program(
                    "program",
                    &launched.command,
                    &launched.arguments,
                    &HashMap::new(),
                    &launched.extension_folder,
                )
            });
            (config, launch)
        });
        Self::with_launchers(programs.collect(), wake)
    }

    fn with_launchers(programs: Vec<(ProgramConfig, Launch)>, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let (failure_sender, failures) = unbounded();
        let wake = Arc::new(wake);
        let programs = programs
            .into_iter()
            .map(|(config, launch)| {
                let (sender, events) = unbounded();
                let (output_sender, failures, wake) = (sender.clone(), failure_sender.clone(), Arc::clone(&wake));
                thread::spawn(move || {
                    if let Err(error) = run(&config, &launch, output_sender, &events) {
                        // Nobody listens any more while the application closes.
                        let _ = failures.send(error);
                        wake();
                    }
                });
                sender
            })
            .collect();
        Self { programs, sent: None, failures }
    }

    pub fn is_empty(&self) -> bool {
        self.programs.is_empty()
    }

    pub fn tell(&mut self, activity: Activity) {
        if self.sent.as_ref() == Some(&activity) {
            return;
        }
        for program in &self.programs {
            // Programs that have ended no longer listen, which was already reported.
            let _ = program.send(Event::Activity(activity.clone()));
        }
        self.sent = Some(activity);
    }

    /// Why programs could not be started or have ended.
    pub fn failures(&self) -> Vec<String> {
        self.failures.try_iter().collect()
    }
}

impl Drop for BackgroundPrograms {
    fn drop(&mut self) {
        for program in &self.programs {
            let _ = program.send(Event::Stop);
        }
    }
}

/// Runs until the program is told to stop. Returns an error if it ends before.
fn run(config: &ProgramConfig, launch: &Launch, sender: Sender<Event>, events: &Receiver<Event>) -> Result<(), String> {
    let Launched { mut input, output, mut process } = launch()?;
    thread::spawn(move || {
        discard(output);
        let _ = sender.send(Event::Ended);
    });
    let start = json!({"event": "start", "editorVersion": env!("CARGO_PKG_VERSION"), "settings": config.settings});
    // A program that no longer reads has ended, which is noticed by its output.
    let _ = write_line(&mut input, &start);
    let mut result = Ok(());
    for event in events {
        match event {
            Event::Activity(activity) => {
                let mut message = json!(activity);
                message["event"] = json!("activity");
                let _ = write_line(&mut input, &message);
            }
            Event::Ended => {
                let errors = process.as_ref().map(RunningProcess::last_errors).unwrap_or_default();
                result = Err(format!("The program {} has stopped. {errors}", config.command).trim_end().to_owned());
                break;
            }
            Event::Stop => break,
        }
    }
    drop(input);
    if let Some(process) = &mut process {
        process.wait_or_kill();
    }
    result
}

fn write_line(input: &mut impl Write, message: &Value) -> io::Result<()> {
    writeln!(input, "{message}")?;
    input.flush()
}

/// Reads everything, because a program would stop once the pipe is full.
fn discard(mut output: impl Read) {
    let _ = io::copy(&mut output, &mut io::sink());
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, PipeReader, PipeWriter};
    use std::time::Duration;

    use super::*;

    const TIMEOUT: Duration = Duration::from_secs(10);

    /// Starts a program whose side of the connection is returned.
    fn start() -> (BackgroundPrograms, BufReader<PipeReader>, PipeWriter, Receiver<()>) {
        let config = ProgramConfig {
            command: "fake".to_owned(),
            arguments: Vec::new(),
            settings: json!({"level": 3}),
            extension_folder: PathBuf::new(),
        };
        let (peer_sender, peers) = unbounded();
        let launch: Launch = Box::new(move || {
            let (program_input, input) = io::pipe().unwrap();
            let (output, program_output) = io::pipe().unwrap();
            peer_sender.send((program_input, program_output)).unwrap();
            Ok(Launched { input: Box::new(input), output: Box::new(output), process: None })
        });
        let (wake, wakes) = unbounded();
        let programs = BackgroundPrograms::with_launchers(vec![(config, launch)], move || wake.send(()).unwrap());
        let (input, output) = peers.recv_timeout(TIMEOUT).unwrap();
        (programs, BufReader::new(input), output, wakes)
    }

    fn receive(input: &mut impl BufRead) -> Value {
        let mut line = String::new();
        input.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }

    #[test]
    fn programs_hear_about_changes_until_their_input_ends() {
        let (mut programs, mut input, _output, _) = start();
        let started = receive(&mut input);
        assert_eq!((&started["event"], &started["settings"]["level"]), (&json!("start"), &json!(3)));
        let editing = Activity { file: Some("a.rs".to_owned()), ..Activity::default() };
        programs.tell(editing.clone());
        programs.tell(editing);
        programs.tell(Activity::default());
        let expected = json!({"event": "activity", "folder": null, "file": "a.rs", "language": null});
        assert_eq!(receive(&mut input), expected);
        assert_eq!(receive(&mut input)["file"], Value::Null);
        drop(programs);
        assert_eq!(input.read_line(&mut String::new()).unwrap(), 0);
    }

    #[test]
    fn a_program_that_ends_is_reported() {
        let (programs, _input, output, wakes) = start();
        drop(output);
        wakes.recv_timeout(TIMEOUT).unwrap();
        assert_eq!(programs.failures(), ["The program fake has stopped."]);
    }
}
