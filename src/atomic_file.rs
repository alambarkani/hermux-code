use std::path::Path;
use std::{fs, io};

/// Writes through a temporary file, so neither a failure nor a crash can leave half a file behind.
pub fn replace(path: &Path, content: &[u8]) -> io::Result<()> {
    let mut temporary_name = path.file_name().unwrap_or_default().to_os_string();
    temporary_name.push(".hermux-tmp");
    let temporary = path.with_file_name(temporary_name);
    let written = write_to_disk(&temporary, content)
        .and_then(|()| match fs::metadata(path) {
            Ok(metadata) => fs::set_permissions(&temporary, metadata.permissions()),
            Err(_) => Ok(()),
        })
        .and_then(|()| fs::rename(&temporary, path));
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written
}

/// Without the sync, a power failure could keep the new name but lose the content.
fn write_to_disk(path: &Path, content: &[u8]) -> io::Result<()> {
    let mut file = fs::File::create(path)?;
    io::Write::write_all(&mut file, content)?;
    file.sync_all()
}
