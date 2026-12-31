use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::thread;

use anyhow::Result;
use crossbeam_channel::{Receiver, Sender, unbounded};

use super::command::run_git;
use super::original_text::{OriginalRequest, OriginalText};
use super::status::{ChangeKind, FileChange, GitStatus};
use crate::editor::text_encoding::TextEncoding;

/// Something the user can do to the repository.
#[derive(Clone, Debug)]
pub enum GitOperation {
    Initialize,
    Stage(Vec<String>),
    Unstage(Vec<String>),
    /// Throws away changes. New files are handled by the caller, which moves them to the Recycle Bin.
    Discard(Vec<String>),
    Commit { message: String, stages_all: bool },
    SwitchBranch(String),
    CreateBranch(String),
    Pull,
    Push { sets_upstream: bool },
    Fetch,
}

enum Request {
    Refresh,
    Run(GitOperation),
    LoadOriginal(OriginalRequest),
}

enum Reply {
    Status(Option<Snapshot>),
    Finished(Option<String>),
    Original(OriginalRequest, Option<String>),
}

struct Snapshot {
    top_level: PathBuf,
    status: GitStatus,
    branches: Vec<String>,
}

/// The repository around the open folder. All Git commands run on one worker thread, in order.
pub struct GitRepository {
    sender: Sender<Request>,
    receiver: Receiver<Reply>,
    snapshot: Option<Snapshot>,
    has_loaded: bool,
    running_operations: usize,
    originals: HashMap<OriginalRequest, OriginalText>,
    originals_revision: u64,
    is_held_back: bool,
}

impl GitRepository {
    pub fn open(root: &Path, wake: impl Fn() + Send + 'static) -> Self {
        let (sender, requests) = unbounded();
        let (replies, receiver) = unbounded();
        let root = root.to_path_buf();
        thread::spawn(move || serve(&root, &requests, &replies, &wake));
        let repository = Self::connected_to(sender, receiver);
        repository.refresh();
        repository
    }

    /// Never runs Git, whose settings in a repository can name programs to run.
    pub fn held_back() -> Self {
        let (sender, _) = unbounded();
        let (_, receiver) = unbounded();
        Self { is_held_back: true, ..Self::connected_to(sender, receiver) }
    }

    pub fn is_held_back(&self) -> bool {
        self.is_held_back
    }

    fn connected_to(sender: Sender<Request>, receiver: Receiver<Reply>) -> Self {
        Self {
            sender,
            receiver,
            snapshot: None,
            has_loaded: false,
            running_operations: 0,
            originals: HashMap::new(),
            originals_revision: 0,
            is_held_back: false,
        }
    }

    pub fn refresh(&self) {
        let _ = self.sender.send(Request::Refresh);
    }

    pub fn run(&mut self, operation: GitOperation) {
        self.running_operations += 1;
        let _ = self.sender.send(Request::Run(operation));
    }

    /// Takes in finished work and returns the errors of failed operations.
    pub fn poll(&mut self) -> Vec<String> {
        let mut errors = Vec::new();
        for reply in self.receiver.try_iter() {
            match reply {
                Reply::Status(snapshot) => {
                    self.snapshot = snapshot;
                    self.has_loaded = true;
                    self.originals.clear();
                    self.originals_revision += 1;
                }
                Reply::Finished(error) => {
                    self.running_operations = self.running_operations.saturating_sub(1);
                    errors.extend(error);
                }
                Reply::Original(request, text) => {
                    let original = text.map_or(OriginalText::Missing, OriginalText::Loaded);
                    self.originals.insert(request, original);
                    self.originals_revision += 1;
                }
            }
        }
        errors
    }

    pub fn has_loaded(&self) -> bool {
        self.has_loaded
    }

    pub fn is_busy(&self) -> bool {
        self.running_operations > 0
    }

    pub fn status(&self) -> Option<&GitStatus> {
        self.snapshot.as_ref().map(|snapshot| &snapshot.status)
    }

    pub fn branches(&self) -> &[String] {
        self.snapshot.as_ref().map_or(&[], |snapshot| &snapshot.branches)
    }

    pub fn absolute_path(&self, relative: &str) -> Option<PathBuf> {
        Some(self.snapshot.as_ref()?.top_level.join(relative))
    }

    pub fn relative_path(&self, path: &Path) -> Option<String> {
        let relative = path.strip_prefix(&self.snapshot.as_ref()?.top_level).ok()?;
        Some(relative.to_string_lossy().replace('\\', "/"))
    }

    /// How a file differs from the last commit, preferring changes that are not staged.
    pub fn change_of(&self, path: &Path) -> Option<ChangeKind> {
        let relative = self.relative_path(path)?;
        let status = self.status()?;
        let find = |changes: &[FileChange]| {
            changes
                .iter()
                .find(|change| {
                    // Git lists a new folder once, with a slash at the end.
                    change.path == relative
                        || change.path.ends_with('/') && relative.starts_with(&change.path)
                })
                .map(|change| change.kind)
        };
        find(&status.unstaged).or_else(|| find(&status.staged))
    }

    pub fn folder_has_changes(&self, folder: &Path) -> bool {
        let (Some(relative), Some(status)) = (self.relative_path(folder), self.status()) else {
            return false;
        };
        let prefix = format!("{relative}/");
        status
            .staged
            .iter()
            .chain(&status.unstaged)
            .any(|change| change.path.starts_with(&prefix))
    }

    /// Changes whenever committed texts were loaded or dropped.
    pub fn originals_revision(&self) -> u64 {
        self.originals_revision
    }

    /// The committed text of a file, read in the encoding of its current text. The fallback is for
    /// versions from before it was converted. Asks for the text in the background the first time.
    pub fn original_text(
        &mut self,
        path: &Path,
        encoding: TextEncoding,
        fallback: TextEncoding,
    ) -> Option<&OriginalText> {
        let request = OriginalRequest { path: self.relative_path(path)?, encoding, fallback };
        if !self.originals.contains_key(&request) {
            self.originals.insert(request.clone(), OriginalText::Loading);
            let _ = self.sender.send(Request::LoadOriginal(request.clone()));
        }
        self.originals.get(&request)
    }
}

fn serve(root: &Path, requests: &Receiver<Request>, replies: &Sender<Reply>, wake: &dyn Fn()) {
    let mut postponed = None;
    while let Some(request) = postponed.take().or_else(|| requests.recv().ok()) {
        let sent = match request {
            Request::Refresh => {
                // Several waiting refreshes would all show the same state.
                postponed = requests
                    .try_iter()
                    .find(|request| !matches!(request, Request::Refresh));
                replies.send(Reply::Status(load_snapshot(root).ok()))
            }
            Request::Run(operation) => {
                let error = run_operation(root, &operation).err();
                let finished = Reply::Finished(error.map(|error| error.to_string()));
                let _ = replies.send(finished);
                replies.send(Reply::Status(load_snapshot(root).ok()))
            }
            Request::LoadOriginal(request) => {
                let bytes = run_git(root, &["show", &format!("HEAD:{}", request.path)], None).ok();
                let text = bytes.and_then(|bytes| request.decode(&bytes));
                replies.send(Reply::Original(request, text))
            }
        };
        if sent.is_err() {
            return;
        }
        wake();
    }
}

fn load_snapshot(root: &Path) -> Result<Snapshot> {
    let top_level = text(run_git(root, &["rev-parse", "--show-toplevel"], None)?);
    let arguments = ["status", "--porcelain=v2", "--branch", "-z", "--untracked-files=all"];
    let status = GitStatus::parse(&text(run_git(root, &arguments, None)?));
    let branches = run_git(root, &["branch", "--format=%(refname:short)"], None)
        .map(text)
        .unwrap_or_default();
    Ok(Snapshot {
        top_level: matching_root(root, Path::new(top_level.trim())),
        status,
        branches: branches.lines().map(str::to_owned).collect(),
    })
}

/// Git prints the real path. When the folder was opened through another spelling of it,
/// the opened spelling is kept so that paths can be compared.
fn matching_root(opened: &Path, top_level: &Path) -> PathBuf {
    let canonical = |path: &Path| std::fs::canonicalize(path).ok();
    let target = canonical(top_level);
    opened
        .ancestors()
        .find(|ancestor| target.is_some() && canonical(ancestor) == target)
        .map_or_else(|| top_level.to_path_buf(), Path::to_path_buf)
}

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8_lossy(&bytes).into_owned()
}

fn run_operation(root: &Path, operation: &GitOperation) -> Result<()> {
    let top_level = run_git(root, &["rev-parse", "--show-toplevel"], None)
        .map(|output| PathBuf::from(text(output).trim()))
        .unwrap_or_else(|_| root.to_path_buf());
    let run = |arguments: &[&str]| run_git(&top_level, arguments, None).map(drop);
    match operation {
        GitOperation::Initialize => run(&["init"]),
        GitOperation::Stage(paths) => run_on_paths(&top_level, &["add", "-A"], paths),
        GitOperation::Unstage(paths) => {
            let has_commits = run(&["rev-parse", "--verify", "HEAD"]).is_ok();
            let arguments: &[&str] = if has_commits {
                &["reset", "-q", "HEAD"]
            } else {
                &["rm", "-q", "-r", "--cached"]
            };
            run_on_paths(&top_level, arguments, paths)
        }
        GitOperation::Discard(paths) => run_on_paths(&top_level, &["checkout", "-q"], paths),
        GitOperation::Commit {
            message,
            stages_all,
        } => {
            if *stages_all {
                run(&["add", "-A"])?;
            }
            run_git(&top_level, &["commit", "-q", "-F", "-"], Some(message)).map(drop)
        }
        GitOperation::SwitchBranch(name) => run(&["switch", name]),
        GitOperation::CreateBranch(name) => run(&["switch", "-c", name]),
        GitOperation::Pull => run(&["pull", "--ff-only"]),
        GitOperation::Push { sets_upstream: true } => run(&["push", "-u", "origin", "HEAD"]),
        GitOperation::Push { .. } => run(&["push"]),
        GitOperation::Fetch => run(&["fetch"]),
    }
}

/// Passes paths in chunks because Windows limits the length of a command line.
fn run_on_paths(root: &Path, arguments: &[&str], paths: &[String]) -> Result<()> {
    const PATHS_PER_COMMAND: usize = 100;
    for chunk in paths.chunks(PATHS_PER_COMMAND) {
        let mut arguments = arguments.to_vec();
        arguments.push("--");
        arguments.extend(chunk.iter().map(String::as_str));
        run_git(root, &arguments, None)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::Duration;

    struct TestRepository {
        folder: tempfile::TempDir,
        repository: GitRepository,
        wakes: Receiver<()>,
    }

    impl TestRepository {
        fn new() -> Self {
            let folder = tempfile::tempdir().unwrap();
            let settings = [["user.name", "Test"], ["user.email", "test@example.com"]];
            run_git(folder.path(), &["init", "-q", "-b", "main"], None).unwrap();
            for [key, value] in settings {
                run_git(folder.path(), &["config", key, value], None).unwrap();
            }
            let (sender, wakes) = unbounded();
            let repository = GitRepository::open(folder.path(), move || {
                let _ = sender.send(());
            });
            let mut this = Self {
                folder,
                repository,
                wakes,
            };
            this.wait_until(GitRepository::has_loaded);
            this
        }

        fn wait_until(&mut self, done: impl Fn(&GitRepository) -> bool) {
            while !done(&self.repository) {
                self.wakes.recv_timeout(Duration::from_secs(20)).expect("git answers");
                assert_eq!(self.repository.poll(), Vec::<String>::new());
            }
        }

        fn run(&mut self, operation: GitOperation) {
            self.repository.has_loaded = false;
            self.repository.run(operation);
            self.wait_until(GitRepository::has_loaded);
        }

        fn counts(&self) -> (usize, usize) {
            let status = self.repository.status().unwrap();
            (status.staged.len(), status.unstaged.len())
        }
    }

    #[test]
    fn files_are_staged_committed_changed_and_restored() {
        let mut test = TestRepository::new();
        let file = test.folder.path().join("note.txt");
        let paths = vec!["note.txt".to_owned()];
        fs::write(&file, "one\n").unwrap();
        test.run(GitOperation::Stage(paths.clone()));
        assert_eq!(test.counts(), (1, 0));
        test.run(GitOperation::Unstage(paths.clone()));
        assert_eq!(test.counts(), (0, 1));
        assert_eq!(test.repository.change_of(&file), Some(ChangeKind::Untracked));
        test.run(GitOperation::Commit {
            message: "Add note".to_owned(),
            stages_all: true,
        });
        assert_eq!(test.counts(), (0, 0));
        assert_eq!(test.repository.branches(), ["main"]);

        fs::write(&file, "two\n").unwrap();
        let (utf8, fallback) = (TextEncoding::Utf8, TextEncoding::WESTERN);
        test.repository.original_text(&file, utf8, fallback);
        test.wait_until(|repository| !repository.originals.values().any(|text| *text == OriginalText::Loading));
        let original = test.repository.original_text(&file, utf8, fallback);
        assert_eq!(original, Some(&OriginalText::Loaded("one\n".to_owned())));
        test.run(GitOperation::Discard(paths));
        assert_eq!(fs::read_to_string(&file).unwrap().trim(), "one");
    }

    #[test]
    fn failed_operations_report_what_git_said() {
        let mut test = TestRepository::new();
        test.repository.run(GitOperation::SwitchBranch("missing".to_owned()));
        let error = loop {
            test.wakes.recv_timeout(Duration::from_secs(20)).unwrap();
            if let Some(error) = test.repository.poll().pop() {
                break error;
            }
        };
        assert!(error.contains("missing"), "{error}");
        assert!(!test.repository.is_busy());
    }
}
