use std::path::Path;
use std::sync::Arc;

use super::closed_file_tokens::ClosedFileTokens;
use crate::editor::buffer::{Buffer, BufferId};
use crate::editor::document::Document;
use crate::editor::editing::Indentation;
use crate::editor::text_decoding::Decoding;
use crate::editor::text_encoding::TextEncoding;
use crate::editor::text_file::{self, LoadError};
use crate::settings::Settings;
use crate::theme::CodeTheme;
use crate::workspace::is_same_path;

/// All open buffers. A buffer can be shown in several tabs.
#[derive(Default)]
pub struct BufferStore {
    buffers: Vec<Buffer>,
    last_id: BufferId,
    closed_file_tokens: ClosedFileTokens,
}

impl BufferStore {
    pub fn iter(&self) -> impl Iterator<Item = &Buffer> {
        self.buffers.iter()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Buffer> {
        self.buffers.iter_mut()
    }

    pub fn get(&self, id: BufferId) -> Option<&Buffer> {
        self.buffers.iter().find(|buffer| buffer.id == id)
    }

    pub fn get_mut(&mut self, id: BufferId) -> Option<&mut Buffer> {
        self.buffers.iter_mut().find(|buffer| buffer.id == id)
    }

    pub fn find(&self, path: &Path) -> Option<BufferId> {
        self.buffers
            .iter()
            .find(|buffer| buffer.document.path().is_some_and(|open| is_same_path(open, path)))
            .map(|buffer| buffer.id)
    }

    /// Detects the encoding unless one is chosen, which has no effect on files that are already open.
    pub fn open(
        &mut self,
        path: &Path,
        chosen_encoding: Option<TextEncoding>,
        theme: &Arc<CodeTheme>,
        settings: &Settings,
    ) -> Result<BufferId, LoadError> {
        if let Some(id) = self.find(path) {
            return Ok(id);
        }
        let detected = Decoding::Detected { fallback: settings.fallback_encoding };
        let loaded = text_file::load(path, chosen_encoding.map_or(detected, Decoding::Chosen))?;
        Ok(self.add_file(Document::from_loaded(path.to_path_buf(), loaded), theme, settings))
    }

    pub fn add_file(&mut self, document: Document, theme: &Arc<CodeTheme>, settings: &Settings) -> BufferId {
        let indentation = if settings.detect_indentation {
            Indentation::detect(&document, settings.indentation())
        } else {
            settings.indentation()
        };
        self.add(document, theme, indentation)
    }

    /// Adds an empty document with the lowest free number in its name.
    pub fn open_untitled(&mut self, theme: &Arc<CodeTheme>, settings: &Settings) -> BufferId {
        let is_used = |number: usize| {
            let title = Document::untitled(number).title();
            self.buffers.iter().any(|buffer| buffer.document.title() == title)
        };
        let number = (1..).find(|number| !is_used(*number)).unwrap_or(1);
        self.add(Document::untitled(number), theme, settings.indentation())
    }

    fn add(&mut self, document: Document, theme: &Arc<CodeTheme>, indentation: Indentation) -> BufferId {
        self.last_id += 1;
        let mut buffer = Buffer::new(self.last_id, document, Arc::clone(theme), indentation);
        if let Some(path) = buffer.document.path()
            && let Some(tokens) = self.closed_file_tokens.take(path, buffer.highlighter.syntax_name())
        {
            buffer.restore_tokens(tokens);
        }
        self.buffers.push(buffer);
        self.last_id
    }

    pub fn remove(&mut self, id: BufferId) -> Option<Buffer> {
        let index = self.buffers.iter().position(|buffer| buffer.id == id)?;
        let mut buffer = self.buffers.remove(index);
        if let Some(tokens) = buffer.take_tokens() {
            self.closed_file_tokens.remember(buffer.highlighter.syntax_name(), tokens);
        }
        Some(buffer)
    }

    /// Forgets what language servers have said about the words in all files.
    pub fn clear_tokens(&mut self) {
        self.buffers.iter_mut().for_each(Buffer::clear_tokens);
        self.closed_file_tokens.clear();
    }

    pub fn unsaved(&self) -> Vec<BufferId> {
        self.buffers
            .iter()
            .filter(|buffer| buffer.document.is_dirty())
            .map(|buffer| buffer.id)
            .collect()
    }
}
