use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::tty::{self, Options, Shell};
use anyhow::{Context, Result};
use crossbeam_channel::{Receiver, Sender, unbounded};

const SCROLLBACK_LINES: usize = 10_000;

type Wake = Arc<dyn Fn() + Send + Sync>;

/// Passes events from the terminal's thread to the interface and asks for a repaint.
#[derive(Clone)]
pub struct EventProxy {
    sender: Sender<Event>,
    wake: Wake,
}

impl EventListener for EventProxy {
    fn send_event(&self, event: Event) {
        let _ = self.sender.send(event);
        (self.wake)();
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridSize {
    pub columns: usize,
    pub rows: usize,
    pub cell_width: f32,
    pub cell_height: f32,
}

impl GridSize {
    fn window_size(self) -> WindowSize {
        WindowSize {
            num_lines: self.rows as u16,
            num_cols: self.columns as u16,
            cell_width: self.cell_width as u16,
            cell_height: self.cell_height as u16,
        }
    }
}

impl Dimensions for GridSize {
    fn total_lines(&self) -> usize {
        self.rows
    }

    fn screen_lines(&self) -> usize {
        self.rows
    }

    fn columns(&self) -> usize {
        self.columns
    }
}

/// What the interface has to do after a terminal event.
#[derive(Debug, PartialEq, Eq)]
pub enum TerminalRequest {
    CopyToClipboard(String),
    Closed,
}

/// One running shell and its screen.
pub struct TerminalSession {
    term: Arc<FairMutex<Term<EventProxy>>>,
    sender: EventLoopSender,
    events: Receiver<Event>,
    size: GridSize,
    shell_name: String,
    program_title: Option<String>,
}

impl TerminalSession {
    pub fn start(shell: &str, folder: Option<&Path>, wake: impl Fn() + Send + Sync + 'static) -> Result<Self> {
        let program = if shell.trim().is_empty() {
            default_shell()
        } else {
            shell.trim().to_owned()
        };
        let size = GridSize {
            columns: 80,
            rows: 24,
            cell_width: 8.0,
            cell_height: 16.0,
        };
        let environment = HashMap::from([
            ("TERM".to_owned(), "xterm-256color".to_owned()),
            ("COLORTERM".to_owned(), "truecolor".to_owned()),
            ("TERM_PROGRAM".to_owned(), "HermuxCode".to_owned()),
        ]);
        let options = Options {
            shell: Some(Shell::new(program.clone(), Vec::new())),
            working_directory: folder.map(Path::to_path_buf).or_else(dirs::home_dir),
            env: environment,
            drain_on_exit: true,
            #[cfg(windows)]
            escape_args: true,
        };
        let pty = tty::new(&options, size.window_size(), 0)
            .with_context(|| format!("Could not start {program}"))?;

        let (event_sender, events) = unbounded();
        let proxy = EventProxy {
            sender: event_sender,
            wake: Arc::new(wake),
        };
        let config = Config {
            scrolling_history: SCROLLBACK_LINES,
            ..Config::default()
        };
        let term = Arc::new(FairMutex::new(Term::new(config, &size, proxy.clone())));
        let event_loop = EventLoop::new(Arc::clone(&term), proxy, pty, true, false)?;
        let sender = event_loop.channel();
        event_loop.spawn();
        Ok(Self {
            term,
            sender,
            events,
            size,
            shell_name: PathBuf::from(&program)
                .file_stem()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or(program),
            program_title: None,
        })
    }

    pub fn label(&self) -> &str {
        &self.shell_name
    }

    pub fn program_title(&self) -> Option<&str> {
        self.program_title.as_deref()
    }

    pub fn poll(&mut self) -> Vec<TerminalRequest> {
        let mut requests = Vec::new();
        for event in self.events.try_iter() {
            match event {
                Event::Title(title) => self.program_title = Some(title),
                Event::ResetTitle => self.program_title = None,
                Event::PtyWrite(text) => send(&self.sender, text.into_bytes()),
                Event::TextAreaSizeRequest(format) => {
                    send(&self.sender, format(self.size.window_size()).into_bytes());
                }
                Event::ClipboardStore(_, text) => {
                    requests.push(TerminalRequest::CopyToClipboard(text));
                }
                Event::Exit | Event::ChildExit(_) => requests.push(TerminalRequest::Closed),
                _ => {}
            }
        }
        requests
    }

    pub fn write(&self, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        self.term.lock().scroll_display(Scroll::Bottom);
        send(&self.sender, bytes);
    }

    pub fn resize(&mut self, size: GridSize) {
        if size == self.size || size.columns < 2 || size.rows < 1 {
            return;
        }
        self.size = size;
        self.term.lock().resize(size);
        let _ = self.sender.send(Msg::Resize(size.window_size()));
    }

    pub fn mode(&self) -> TermMode {
        *self.term.lock().mode()
    }

    /// Scrolls the history, or sends arrow keys to full-screen programs that expect them.
    pub fn scroll(&self, lines: i32) {
        let mut term = self.term.lock();
        let scrolls_program = term
            .mode()
            .contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL);
        if scrolls_program {
            let arrow: &[u8] = if lines > 0 { b"\x1bOA" } else { b"\x1bOB" };
            drop(term);
            send(&self.sender, arrow.repeat(lines.unsigned_abs() as usize));
        } else {
            term.scroll_display(Scroll::Delta(lines));
        }
    }

    pub fn start_selection(&self, point: Point, side: Side, kind: SelectionType) {
        self.term.lock().selection = Some(Selection::new(kind, point, side));
    }

    pub fn extend_selection(&self, point: Point, side: Side) {
        if let Some(selection) = &mut self.term.lock().selection {
            selection.update(point, side);
        }
    }

    pub fn clear_selection(&self) {
        self.term.lock().selection = None;
    }

    pub fn selected_text(&self) -> Option<String> {
        self.term.lock().selection_to_string().filter(|text| !text.is_empty())
    }

    pub fn clear(&self) {
        self.term.lock().grid_mut().clear_history();
        // Form feed makes the shell redraw its prompt at the top.
        send(&self.sender, vec![0x0c]);
    }

    pub fn with_term<R>(&self, read: impl FnOnce(&Term<EventProxy>) -> R) -> R {
        read(&self.term.lock())
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        let _ = self.sender.send(Msg::Shutdown);
    }
}

fn send(sender: &EventLoopSender, bytes: Vec<u8>) {
    let _ = sender.send(Msg::Input(bytes.into()));
}

fn default_shell() -> String {
    if cfg!(windows) {
        let has_program = |name: &str| {
            std::env::var_os("PATH")
                .is_some_and(|paths| std::env::split_paths(&paths).any(|path| path.join(name).is_file()))
        };
        if has_program("pwsh.exe") { "pwsh.exe" } else { "powershell.exe" }.to_owned()
    } else {
        std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::index::{Column, Line};
    use std::time::Duration;

    #[test]
    fn a_shell_runs_commands_in_the_given_folder() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("marker-file.txt"), "").unwrap();
        let (sender, wakes) = unbounded();
        let shell = if cfg!(windows) { "cmd.exe" } else { "/bin/sh" };
        let mut session = TerminalSession::start(shell, Some(folder.path()), move || {
            let _ = sender.send(());
        })
        .unwrap();
        let command = if cfg!(windows) { "dir /b\r" } else { "ls\r" };
        session.write(command.as_bytes().to_vec());
        let screen = |session: &TerminalSession| {
            session.with_term(|term| {
                term.bounds_to_string(
                    Point::new(Line(0), Column(0)),
                    Point::new(term.bottommost_line(), term.last_column()),
                )
            })
        };
        while !screen(&session).contains("marker-file.txt") {
            wakes.recv_timeout(Duration::from_secs(20)).expect("the shell prints the file name");
            session.poll();
        }
        session.write(b"exit\r".to_vec());
        while !session.poll().contains(&TerminalRequest::Closed) {
            wakes.recv_timeout(Duration::from_secs(20)).expect("the shell exits");
        }
    }
}
