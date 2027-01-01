//! Starting other programs.

pub mod launcher;
mod program;
pub mod running_programs;

use std::process::Command;

/// Keeps console programs from flashing a window on Windows.
#[cfg(windows)]
pub fn hide_console_window(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
pub fn hide_console_window(_command: &mut Command) {}
