use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};

use crate::libraries::Library;

/// Libraries that are published without the text of their license. These are from their repositories.
const MISSING_TEXTS: &[(&[&str], &str)] = &[
    (&["accesskit_winit"], include_str!("../licenses/accesskit-winit.txt")),
    (&["accesskit", "accesskit_consumer", "accesskit_windows"], include_str!("../licenses/accesskit.txt")),
    (&["clipboard-win"], include_str!("../licenses/clipboard-win.txt")),
    (
        &[
            "ecolor", "eframe", "egui", "egui-winit", "egui_extras", "egui_glow", "emath", "epaint",
            "epaint_default_fonts",
        ],
        include_str!("../licenses/egui.txt"),
    ),
    (&["profiling"], include_str!("../licenses/profiling.txt")),
];

const FOLDERS_WITHOUT_LINKED_CODE: [&str; 4] = ["benches", "examples", "target", "tests"];

pub fn texts_of(library: &Library) -> Result<Vec<String>> {
    let mut own = Vec::new();
    let mut of_parts = Vec::new();
    collect(library.folder(), Position::Library, &mut own, &mut of_parts)?;
    if has_a_choice(library.license.as_deref().unwrap_or_default()) {
        choose_a_license(&mut own);
    }
    let missing = MISSING_TEXTS.iter().filter(|(names, _)| names.contains(&library.name.as_str()));
    let mut texts: Vec<String> = missing.map(|(_, text)| text.to_string()).collect();
    if own.is_empty() && texts.is_empty() {
        bail!("{} comes without the text of its license. Add it to `MISSING_TEXTS`.", library.name);
    }
    texts.extend(own.into_iter().chain(of_parts).map(|file| file.text));
    Ok(texts)
}

struct LicenseFile {
    name: String,
    text: String,
}

#[derive(Clone, Copy, PartialEq)]
enum Position {
    Library,
    LicensesOfLibrary,
    /// Code or fonts of somebody else inside of the library.
    Part,
    Fonts,
}

fn collect(
    folder: &Path,
    position: Position,
    own: &mut Vec<LicenseFile>,
    of_parts: &mut Vec<LicenseFile>,
) -> Result<()> {
    let mut entries = fs::read_dir(folder)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if entry.file_type()?.is_dir() {
            let inner = match name.as_str() {
                "licenses" if position == Position::Library => Position::LicensesOfLibrary,
                "fonts" => Position::Fonts,
                _ => Position::Part,
            };
            if !FOLDERS_WITHOUT_LINKED_CODE.contains(&name.as_str()) && !name.starts_with('.') {
                collect(&entry.path(), inner, own, of_parts)?;
            }
            continue;
        }
        let is_license = match position {
            Position::Library | Position::Part => is_license_name(&name),
            Position::LicensesOfLibrary => true,
            Position::Fonts => name.ends_with(".txt"),
        };
        if is_license {
            let path = entry.path();
            let text = fs::read_to_string(&path).with_context(|| format!("{} is not readable", path.display()))?;
            let files = if matches!(position, Position::Part | Position::Fonts) { &mut *of_parts } else { &mut *own };
            files.push(LicenseFile { name, text });
        }
    }
    Ok(())
}

fn is_license_name(name: &str) -> bool {
    let is_code = [".rs", ".c", ".h", ".py"].iter().any(|ending| name.ends_with(ending));
    !is_code && ["licen", "unlicen", "copying", "copyright", "notice"].iter().any(|start| name.starts_with(start))
}

fn has_a_choice(license: &str) -> bool {
    !license.contains(" AND ") && (license.contains(" OR ") || license.contains('/'))
}

/// One of the offered licenses is enough, and MIT is the one of HermuxCode.
fn choose_a_license(files: &mut Vec<LicenseFile>) {
    let is_notice = |name: &str| name.starts_with("copyright") || name.starts_with("notice");
    if files.iter().any(|file| file.name.contains("mit")) {
        files.retain(|file| file.name.contains("mit") || is_notice(&file.name));
    } else {
        files.retain(|file| !file.name.contains("gpl"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chosen(names: &[&str]) -> Vec<String> {
        let file = |name: &&str| LicenseFile { name: name.to_string(), text: String::new() };
        let mut files = names.iter().map(file).collect();
        choose_a_license(&mut files);
        files.into_iter().map(|file| file.name).collect()
    }

    #[test]
    fn one_of_several_licenses_is_chosen() {
        assert!(has_a_choice("MIT OR Apache-2.0") && has_a_choice("Unlicense/MIT"));
        assert!(!has_a_choice("MIT") && !has_a_choice("(MIT OR Apache-2.0) AND Unicode-3.0"));
        assert_eq!(chosen(&["copyright", "license-apache", "license-mit"]), ["copyright", "license-mit"]);
        assert_eq!(chosen(&["license-apache", "license-gplv2"]), ["license-apache"]);
    }

    #[test]
    fn license_files_are_recognized() {
        assert!(["license", "unlicense", "copying", "license-mit.md"].into_iter().all(is_license_name));
        assert!(!is_license_name("license.rs") && !is_license_name("readme.md"));
    }
}
