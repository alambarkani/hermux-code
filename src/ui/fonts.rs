use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{Context, FontData, FontDefinitions, FontFamily, FontId};

const CODE: &[u8] = include_bytes!("../../assets/fonts/JetBrainsMono.ttf");
const CODE_ITALIC: &[u8] = include_bytes!("../../assets/fonts/JetBrainsMono-Italic.ttf");
const CODICONS: &[u8] = include_bytes!("../../assets/icons/codicon.ttf");
const FILE_ICONS: &[u8] = include_bytes!("../../assets/icons/seti.ttf");

const CODE_ITALIC_FAMILY: &str = "code-italic";
const SEMIBOLD_FAMILY: &str = "interface-semibold";
const ICON_FAMILY: &str = "codicons";
const FILE_ICON_FAMILY: &str = "file-icons";

/// Installs JetBrains Mono for code, the system font for the interface, and the icon fonts.
pub fn install(context: &Context) {
    let mut fonts = FontDefinitions::default();
    let defaults = fonts.families[&FontFamily::Proportional].clone();
    let mut add = |name: &str, data: FontData| {
        fonts.font_data.insert(name.to_owned(), Arc::new(data));
        name.to_owned()
    };

    let code = add("JetBrains Mono", FontData::from_static(CODE));
    let code_italic = add("JetBrains Mono Italic", FontData::from_static(CODE_ITALIC));
    let codicons = add("Codicons", FontData::from_static(CODICONS));
    let file_icons = add("Seti", FontData::from_static(FILE_ICONS));
    let mut load_system_font = |file: &str| {
        let data = std::fs::read(system_font_folder()?.join(file)).ok()?;
        Some(add(file, FontData::from_owned(data)))
    };
    let interface = load_system_font("segoeui.ttf");
    let semibold = load_system_font("seguisb.ttf").or_else(|| interface.clone());
    let symbols = load_system_font("seguisym.ttf");

    let with_fallbacks = |first: Vec<Option<String>>| -> Vec<String> {
        first
            .into_iter()
            .chain([symbols.clone()])
            .flatten()
            .chain(defaults.clone())
            .collect()
    };
    let families = [
        (FontFamily::Proportional, with_fallbacks(vec![interface.clone()])),
        (FontFamily::Name(SEMIBOLD_FAMILY.into()), with_fallbacks(vec![semibold])),
        (FontFamily::Monospace, with_fallbacks(vec![Some(code.clone()), interface.clone()])),
        (
            FontFamily::Name(CODE_ITALIC_FAMILY.into()),
            with_fallbacks(vec![Some(code_italic), Some(code), interface]),
        ),
        (FontFamily::Name(ICON_FAMILY.into()), vec![codicons]),
        (FontFamily::Name(FILE_ICON_FAMILY.into()), vec![file_icons]),
    ];
    fonts.families.extend(families);
    context.set_fonts(fonts);
}

fn system_font_folder() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts"))
}

pub fn interface(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD_FAMILY.into()))
}

pub fn code(size: f32) -> FontId {
    FontId::monospace(size)
}

pub fn code_italic(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(CODE_ITALIC_FAMILY.into()))
}

pub fn icon(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(ICON_FAMILY.into()))
}

pub fn file_icon(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FILE_ICON_FAMILY.into()))
}
