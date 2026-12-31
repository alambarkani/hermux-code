use std::fs;
use std::path::Path;

use anyhow::{Context, Result};

use crate::document::Component;

/// Everything that is not a library from crates.io.
pub fn components(repository: &Path) -> Result<Vec<Component>> {
    let asset = |name: &str, license: &str, source: &str, author: &str, file: &str| -> Result<Component> {
        let path = repository.join("assets").join(file);
        let text = fs::read_to_string(&path).with_context(|| format!("{} is not readable", path.display()))?;
        Ok(component(name, license, source, author, vec![text]))
    };
    Ok(vec![
        asset(
            "JetBrains Mono (font)",
            "OFL-1.1",
            "https://github.com/JetBrains/JetBrainsMono",
            "The JetBrains Mono Project Authors",
            "fonts/JetBrainsMono-LICENSE.txt",
        )?,
        asset(
            "Codicons (icons)",
            "CC-BY-4.0",
            "https://github.com/microsoft/vscode-codicons",
            "Microsoft Corporation",
            "icons/codicon-LICENSE.txt",
        )?,
        asset(
            "Seti UI (file icons)",
            "MIT",
            "https://github.com/jesseweed/seti-ui",
            "Jesse Weed",
            "icons/seti-LICENSE.txt",
        )?,
        component(
            "Syntax definitions of two-face",
            "MIT, BSD-2-Clause, BSD-3-Clause and Apache-2.0",
            two_face::acknowledgement::url(),
            "",
            two_face::acknowledgement::listing().for_syntaxes().iter().map(|license| license.text.clone()).collect(),
        ),
        component(
            "Rust standard library",
            "MIT OR Apache-2.0",
            "https://github.com/rust-lang/rust",
            "The Rust Project Developers",
            vec![include_str!("../licenses/rust-standard-library.txt").to_owned()],
        ),
    ])
}

fn component(name: &str, license: &str, source: &str, author: &str, texts: Vec<String>) -> Component {
    let authors = if author.is_empty() { Vec::new() } else { vec![author.to_owned()] };
    Component { name: name.to_owned(), license: license.to_owned(), source: source.to_owned(), authors, texts }
}
