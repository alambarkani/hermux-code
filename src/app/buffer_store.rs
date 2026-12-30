use std::path::Path;
use std::sync::Arc;

use syntect::highlighting::Theme;

use crate::editor::buffer::{Buffer, BufferId};
use crate::editor::document::Document;
use crate::editor::editing::Indentation;
use crate::editor::text_file::{self, LoadError};
use crate::settings::Settings;

/// All open buffers. A buffer can be shown in several tabs.
#[derive(Default)]
pub struct BufferStore {
    buffers: Vec<Buffer>,
    last_id: BufferId,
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

    pub fn open(&mut self, path: &Path, theme: &Arc<Theme>, settings: &Settings) -> Result<BufferId, LoadError> {
        if let Some(id) = self.find(path) {
            return Ok(id);
        }
        let loaded = text_file::load(path)?;
        let document = Document::from_loaded(path.to_path_buf(), loaded);
        let indentation = if settings.detect_indentation {
            Indentation::detect(&document, settings.indentation())
        } else {
            settings.indentation()
        };
        Ok(self.add(document, theme, indentation))
    }

    /// Adds an empty document with the lowest free number in its name.
    pub fn open_untitled(&mut self, theme: &Arc<Theme>, settings: &Settings) -> BufferId {
        let is_used = |number: usize| {
            let title = Document::untitled(number).title();
            self.buffers.iter().any(|buffer| buffer.document.title() == title)
        };
        let number = (1..).find(|number| !is_used(*number)).unwrap_or(1);
        self.add(Document::untitled(number), theme, settings.indentation())
    }

    fn add(&mut self, document: Document, theme: &Arc<Theme>, indentation: Indentation) -> BufferId {
        self.last_id += 1;
        self.buffers
            .push(Buffer::new(self.last_id, document, Arc::clone(theme), indentation));
        self.last_id
    }

    pub fn remove(&mut self, id: BufferId) -> Option<Buffer> {
        let index = self.buffers.iter().position(|buffer| buffer.id == id)?;
        Some(self.buffers.remove(index))
    }

    pub fn unsaved(&self) -> Vec<BufferId> {
        self.buffers
            .iter()
            .filter(|buffer| buffer.document.is_dirty())
            .map(|buffer| buffer.id)
            .collect()
    }
}

/// Windows ignores case in paths and accepts both slashes.
pub fn is_same_path(first: &Path, second: &Path) -> bool {
    if cfg!(windows) {
        let normalize = |path: &Path| path.to_string_lossy().replace('/', "\\").to_lowercase();
        normalize(first) == normalize(second)
    } else {
        first == second
    }
}
