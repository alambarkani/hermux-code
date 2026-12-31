use std::path::Path;

use super::HermuxApp;
use crate::editor::buffer::BufferId;
use crate::editor::document::{Document, Edit};
use crate::editor::edit_narrowing::narrow_edits;
use crate::editor::text_decoding::Decoding;
use crate::editor::text_encoding::TextEncoding;
use crate::editor::text_file::{self, FileFormat};
use crate::language::text::{FileEdits, TextEdit, TextPosition};
use crate::workspace::relative_label;

/// The edits of one file, checked against its current text.
enum PreparedFile {
    Open { id: BufferId, edits: Vec<Edit> },
    Closed { document: Box<Document>, format: FileFormat, edits: Vec<Edit> },
}

pub(super) struct EditSummary {
    pub place_count: usize,
    pub file_count: usize,
}

impl HermuxApp {
    /// Edits files together, or none of them if one cannot be edited as asked. Open files stay
    /// unsaved, so that the change can be reviewed and undone there.
    pub(super) fn apply_workspace_edit(&mut self, files: &[FileEdits]) -> Result<EditSummary, String> {
        let prepared = files
            .iter()
            .filter(|file| !file.edits.is_empty())
            .map(|file| {
                self.prepare_file(file)
                    .map_err(|error| format!("{}: {error}", relative_label(self.root(), &file.path)))
            })
            .collect::<Result<Vec<_>, String>>()?;
        let mut summary = EditSummary { place_count: 0, file_count: 0 };
        for file in prepared {
            let place_count = match file {
                PreparedFile::Open { id, edits } => {
                    let count = edits.len();
                    if let Some(buffer) = self.buffers.get_mut(id) {
                        buffer.document.apply_keeping_selections(edits);
                    }
                    self.groups.pin_buffer(id);
                    count
                }
                PreparedFile::Closed { mut document, format, edits } => {
                    let count = edits.len();
                    document.apply_keeping_selections(edits);
                    if let Err(error) = save(&document, format) {
                        self.notifications.error(format!("{} was not changed: {error}", document.title()));
                        continue;
                    }
                    // The next change would otherwise be based on the old text.
                    self.language_servers.files_changed(document.path());
                    count
                }
            };
            summary.place_count += place_count;
            summary.file_count += 1;
        }
        self.search.restart();
        if let Some(folder) = &self.folder {
            folder.repository.refresh();
        }
        Ok(summary)
    }

    fn prepare_file(&self, file: &FileEdits) -> Result<PreparedFile, String> {
        const OUTDATED: &str = "the changes do not fit the text of the file";
        if let Some(buffer) = self.buffers.find(&file.path).and_then(|id| self.buffers.get(id)) {
            let edits = document_edits(&buffer.document, &file.edits).ok_or(OUTDATED)?;
            return Ok(PreparedFile::Open { id: buffer.id, edits });
        }
        let (document, format) = load(&file.path, self.settings.fallback_encoding)?;
        let edits = document_edits(&document, &file.edits).ok_or(OUTDATED)?;
        Ok(PreparedFile::Closed { document: Box::new(document), format, edits })
    }
}

fn load(path: &Path, fallback: TextEncoding) -> Result<(Document, FileFormat), String> {
    let loaded = text_file::load(path, Decoding::Detected { fallback }).map_err(|error| error.to_string())?;
    let format = loaded.format;
    if format.encoding != TextEncoding::Utf8 {
        // Language servers read files as UTF-8, so the edits could be meant for other characters.
        return Err(format!("it is stored as {}. Open it and try again", format.encoding.name()));
    }
    Ok((Document::from_loaded(path.to_path_buf(), loaded), format))
}

fn save(document: &Document, format: FileFormat) -> Result<(), String> {
    let path = document.path().ok_or("it has no path")?;
    text_file::save(path, &document.text(), format)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

/// Sorted edits with offsets, or `None` if they overlap or lie outside of the text.
pub(super) fn document_edits(document: &Document, edits: &[TextEdit]) -> Option<Vec<Edit>> {
    let offset = |position: TextPosition| {
        let exists = position.line < document.line_count() && position.column <= document.line_length(position.line);
        exists.then(|| document.offset_at(position.line, position.column))
    };
    let mut converted = edits
        .iter()
        .map(|edit| {
            let (start, end) = (offset(edit.start)?, offset(edit.end)?);
            (start <= end).then(|| Edit::new(start..end, edit.text.replace("\r\n", "\n")))
        })
        .collect::<Option<Vec<_>>>()?;
    converted.sort_by_key(|edit| (edit.range.start, edit.range.end));
    let overlaps = converted.windows(2).any(|pair| pair[0].range.end > pair[1].range.start);
    (!overlaps).then(|| narrow_edits(document.rope(), converted))
}
