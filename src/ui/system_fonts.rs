use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{Context, FallbackRequest, FontData, FontInsert, FontProvider};

const THAI: &[RangeInclusive<char>] = &['\u{e01}'..='\u{e3a}', '\u{e3f}'..='\u{e5b}'];
const KOREAN: &[RangeInclusive<char>] = &['\u{1100}'..='\u{11ff}', '\u{3130}'..='\u{318f}', '\u{ac00}'..='\u{d7a3}'];
const CHINESE_AND_JAPANESE: &[RangeInclusive<char>] =
    &['\u{2e80}'..='\u{312f}', '\u{3190}'..='\u{9fff}', '\u{f900}'..='\u{faff}', '\u{ff00}'..='\u{ffef}'];

/// Large fonts of Windows, which are only read once a text needs them.
const FALLBACKS: [ScriptFont; 5] = [
    ScriptFont { file: "LeelawUI.ttf", characters: THAI },
    ScriptFont { file: "malgun.ttf", characters: KOREAN },
    ScriptFont { file: "msyh.ttc", characters: CHINESE_AND_JAPANESE },
    ScriptFont { file: "YuGothM.ttc", characters: CHINESE_AND_JAPANESE },
    ScriptFont { file: "msjh.ttc", characters: CHINESE_AND_JAPANESE },
];

struct ScriptFont {
    file: &'static str,
    characters: &'static [RangeInclusive<char>],
}

impl FontProvider for ScriptFont {
    fn font_for(&self, request: &FallbackRequest<'_>) -> Option<FontInsert> {
        let character = request.cluster.chars().next()?;
        if !self.characters.iter().any(|range| range.contains(&character)) {
            return None;
        }
        Some(FontInsert::new(self.file, read_system_font(self.file)?, Vec::new()))
    }
}

pub fn install_fallbacks(context: &Context) {
    for font in FALLBACKS {
        context.add_font_provider(Arc::new(font));
    }
}

pub fn read_system_font(file: &str) -> Option<FontData> {
    let folder = PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts");
    std::fs::read(folder.join(file)).ok().map(FontData::from_owned)
}
