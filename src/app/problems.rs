use std::path::Path;

use super::HermuxApp;
use super::action::{Action, Location};
use crate::editor::buffer::Buffer;
use crate::language::problems::{FileProblems, Problem, Severity};
use crate::ui::quick_input::{Choice, QuickInput};
use crate::workspace::is_same_path;

/// The problems of all files in the project that language servers have looked at.
#[derive(Default)]
pub(super) struct ProblemList {
    files: Vec<KnownFile>,
    last_version: u64,
}

struct KnownFile {
    problems: FileProblems,
    version: u64,
}

impl ProblemList {
    pub fn replace(&mut self, problems: FileProblems) {
        self.files.retain(|known| !is_same_path(&known.problems.path, &problems.path));
        if !problems.problems.is_empty() {
            self.last_version += 1;
            self.files.push(KnownFile { problems, version: self.last_version });
        }
    }

    pub fn clear(&mut self) {
        self.files.clear();
    }

    pub fn count(&self, severity: Severity) -> usize {
        let problems = self.files.iter().flat_map(|file| &file.problems.problems);
        problems.filter(|problem| problem.severity == severity).count()
    }

    fn file(&self, path: &Path) -> Option<&KnownFile> {
        self.files.iter().find(|known| is_same_path(&known.problems.path, path))
    }
}

impl HermuxApp {
    pub(super) fn update_problems_in_buffers(&mut self) {
        for buffer in self.buffers.iter_mut() {
            let known = buffer.document.path().and_then(|path| self.problems.file(path));
            let version = known.map_or(0, |known| known.version);
            if buffer.problems_version() != version {
                buffer.set_problems(version, known.map(|known| &known.problems));
            }
        }
    }

    /// Goes around at the end of the file, and tells what the problem is.
    pub(super) fn go_to_problem(&mut self, forward: bool) {
        let Some(buffer) = self.active_buffer_id().and_then(|id| self.buffers.get(id)) else {
            return;
        };
        let cursor = buffer.document.primary().head;
        let offsets: Vec<usize> = buffer.problems().into_iter().map(|(offset, _)| offset).collect();
        let next = if forward {
            offsets.iter().find(|offset| **offset > cursor).or(offsets.first())
        } else {
            offsets.iter().rev().find(|offset| **offset < cursor).or(offsets.last())
        };
        let Some(offset) = next else {
            self.notifications.info("No errors or warnings in this file.");
            return;
        };
        let (line, column) = buffer.document.line_and_column(*offset);
        self.go_to(&Location { line, columns: column..column });
        self.request_explanation();
    }

    pub(super) fn choose_problem(&mut self) {
        let mut found: Vec<(Severity, String, Choice)> = Vec::new();
        for file in &self.problems.files {
            let path = &file.problems.path;
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let mut add = |line: usize, column: usize, problem: &Problem| {
                let choice = Choice {
                    label: problem.message.lines().next().unwrap_or_default().to_owned(),
                    detail: format!("{} · {name}:{}", severity_name(problem.severity), line + 1),
                    action: Action::OpenFile {
                        path: path.clone(),
                        location: Some(Location { line, columns: column..column }),
                        is_preview: true,
                    },
                };
                found.push((problem.severity, format!("{}:{line:08}", path.display()), choice));
            };
            let has_path = |buffer: &&Buffer| buffer.document.path().is_some_and(|open| is_same_path(open, path));
            match self.buffers.iter().find(has_path) {
                Some(buffer) => {
                    for (offset, problem) in buffer.problems() {
                        let (line, column) = buffer.document.line_and_column(offset);
                        add(line, column, problem);
                    }
                }
                None => {
                    let problems = file.problems.problems.iter();
                    problems.for_each(|problem| add(problem.start.line, problem.start.column, problem));
                }
            }
        }
        if found.is_empty() {
            self.notifications.info("No errors or warnings have been reported.");
            return;
        }
        found.sort_by(|(severity, place, _), (other_severity, other_place, _)| {
            (severity, place).cmp(&(other_severity, other_place))
        });
        let choices = found.into_iter().map(|(_, _, choice)| choice).collect();
        self.quick_input = Some(QuickInput::choices("Search errors and warnings", choices));
    }
}

fn severity_name(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "Error",
        Severity::Warning => "Warning",
        Severity::Information => "Info",
    }
}
