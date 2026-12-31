use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::{fs, io, panic, thread};

const MAX_BYTES: u64 = 1024 * 1024;

/// Writes every panic of any thread to a file, because the installed program has no console.
/// Leaves out the call stack, which has no names without debug symbols.
pub fn record_panics(path: PathBuf) {
    let show_in_console = panic::take_hook();
    panic::set_hook(Box::new(move |panic| {
        let thread = thread::current();
        let name = thread.name().unwrap_or("without a name");
        let report = format!("Thread: {name}\n{panic}");
        // There is nobody left to tell when this fails.
        let _ = record(&path, &report);
        show_in_console(panic);
    }));
}

pub fn record(path: &Path, report: &impl Display) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let is_full = fs::metadata(path).is_ok_and(|metadata| metadata.len() > MAX_BYTES);
    let mut file = fs::File::options()
        .create(true)
        .write(true)
        .append(!is_full)
        .truncate(is_full)
        .open(path)?;
    let entry = format!(
        "=== {}, HermuxCode {}, {} {}\n{report}\n\n",
        jiff::Timestamp::now(),
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
    );
    io::Write::write_all(&mut file, entry.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_are_added_until_the_file_is_full() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("config").join("crash.log");
        record(&path, &"first").unwrap();
        record(&path, &"second").unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.find("first").unwrap() < text.find("second").unwrap(), "{text}");
        assert!(text.contains(env!("CARGO_PKG_VERSION")));

        fs::write(&path, vec![b'x'; MAX_BYTES as usize + 1]).unwrap();
        record(&path, &"third").unwrap();
        assert!(fs::read_to_string(&path).unwrap().starts_with("==="));
    }
}
