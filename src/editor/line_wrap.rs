/// The width of characters outside of ASCII, in columns.
pub type CharWidth<'a> = &'a mut dyn FnMut(char) -> f32;

const MIN_WIDTH_OF_WIDE_CHARACTERS: f32 = 1.5;

/// The space that wrapped lines have, in columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WrapSize {
    pub row_width: usize,
    pub tab_width: usize,
}

/// How a line that is too long for one row continues in the next ones.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LineWrap {
    /// The first character of each row after the first one.
    breaks: Vec<usize>,
    /// How far the rows after the first one are indented, in columns.
    indent: usize,
    /// The whole line in columns, as if it had enough space.
    width: f32,
}

impl LineWrap {
    pub fn new(line: impl Iterator<Item = char> + Clone, size: WrapSize, char_width: CharWidth) -> Self {
        let mut position = RowPosition::default();
        for character in line.clone() {
            position.advance(character, size.tab_width, char_width);
        }
        let mut wrap = Self { width: position.width, ..Self::default() };
        if !wrap.fits(size) {
            let characters: Vec<char> = line.collect();
            wrap.indent = continuation_indent(&characters, size);
            wrap.breaks = find_breaks(&characters, wrap.indent, size, char_width);
        }
        wrap
    }

    pub fn fits(&self, size: WrapSize) -> bool {
        self.width <= size.row_width as f32
    }

    pub fn is_wrapped(&self) -> bool {
        !self.breaks.is_empty()
    }

    pub fn row_count(&self) -> usize {
        self.breaks.len() + 1
    }

    pub fn row_of(&self, column: usize) -> usize {
        self.breaks.partition_point(|start| *start <= column)
    }

    pub fn row_start(&self, row: usize) -> usize {
        row.checked_sub(1).map_or(0, |previous| self.breaks[previous])
    }

    /// Where the row ends, unless it is the last one.
    pub fn row_end(&self, row: usize) -> Option<usize> {
        self.breaks.get(row).copied()
    }

    pub fn row_indent(&self, row: usize) -> usize {
        if row == 0 { 0 } else { self.indent }
    }
}

#[derive(Clone, Copy, Default)]
struct RowPosition {
    width: f32,
    /// Tab stops count characters, whatever their width.
    screen_column: usize,
}

impl RowPosition {
    fn advance(&mut self, character: char, tab_width: usize, char_width: CharWidth) {
        let columns = if character == '\t' { tab_width - self.screen_column % tab_width } else { 1 };
        self.width += if character.is_ascii() { columns as f32 } else { char_width(character) };
        self.screen_column += columns;
    }
}

/// Rows line up with the start of the text, as long as that leaves enough space for them.
fn continuation_indent(characters: &[char], size: WrapSize) -> usize {
    let mut width = 0;
    for character in characters {
        match character {
            ' ' => width += 1,
            '\t' => width += size.tab_width - width % size.tab_width,
            _ => break,
        }
    }
    if width * 2 <= size.row_width { width } else { 0 }
}

fn find_breaks(characters: &[char], indent: usize, size: WrapSize, char_width: CharWidth) -> Vec<usize> {
    let mut breaks = Vec::new();
    let (mut row_start, mut row_indent) = (0, 0);
    while let Some(next) = next_break(characters, row_start, size.row_width - row_indent, size.tab_width, char_width) {
        breaks.push(next);
        (row_start, row_indent) = (next, indent);
    }
    breaks
}

/// Prefers to break after spaces, then after signs, and breaks words only if they are longer than a row.
fn next_break(
    characters: &[char],
    row_start: usize,
    available: usize,
    tab_width: usize,
    char_width: CharWidth,
) -> Option<usize> {
    let mut position = RowPosition::default();
    let (mut after_space, mut after_sign) = (None, None);
    let mut has_text = false;
    let mut previous: Option<(char, bool)> = None;
    for (index, character) in characters.iter().copied().enumerate().skip(row_start) {
        let width_before = position.width;
        position.advance(character, tab_width, char_width);
        let is_wide = position.width - width_before >= MIN_WIDTH_OF_WIDE_CHARACTERS && character != '\t';
        if let Some((before, was_wide)) = previous.filter(|_| has_text) {
            if before.is_whitespace() && !character.is_whitespace() || is_wide || was_wide {
                after_space = Some(index);
            } else if !before.is_alphanumeric() && before != '_' && character.is_alphanumeric() {
                after_sign = Some(index);
            }
        }
        // One space may stand in the margin, so that the next row does not start with it.
        let limit = if character == ' ' { available + 1 } else { available };
        if position.width > limit as f32 && index > row_start {
            let after_word = after_space.or(after_sign).filter(|_| character != ' ');
            return Some(after_word.unwrap_or(index));
        }
        has_text |= !character.is_whitespace();
        previous = Some((character, is_wide));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(line: &str, row_width: usize) -> Vec<String> {
        let size = WrapSize { row_width, tab_width: 4 };
        let wrap = LineWrap::new(line.chars(), size, &mut |_| 2.0);
        let characters: Vec<char> = line.chars().collect();
        (0..wrap.row_count())
            .map(|row| {
                let end = wrap.row_end(row).unwrap_or(characters.len());
                let text: String = characters[wrap.row_start(row)..end].iter().collect();
                " ".repeat(wrap.row_indent(row)) + &text
            })
            .collect()
    }

    #[test]
    fn rows_end_after_words_then_after_signs_and_last_inside_of_words() {
        assert_eq!(rows("one two three", 13), ["one two three"]);
        assert_eq!(rows("one two three", 9), ["one two ", "three"]);
        assert_eq!(rows("one two three", 7), ["one two ", "three"]);
        assert_eq!(rows("first.second(third)", 9), ["first.", "second(", "third)"]);
        assert_eq!(rows("one two   ", 7), ["one two ", "  "]);
        assert_eq!(rows("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(rows("", 4), [""]);
    }

    #[test]
    fn rows_keep_the_indentation_unless_it_takes_most_of_the_space() {
        assert_eq!(rows("  one two three", 9), ["  one two ", "  three"]);
        assert_eq!(rows("\tone two", 8), ["\tone ", "    two"]);
        assert_eq!(rows("      one two", 9), ["      one ", "two"]);
    }

    #[test]
    fn wide_characters_take_their_space_and_need_no_spaces_to_break() {
        assert_eq!(rows("漢字漢字漢", 5), ["漢字", "漢字", "漢"]);
        assert_eq!(rows("ab 漢字漢字", 7), ["ab 漢字", "漢字"]);
    }

    #[test]
    fn columns_belong_to_the_row_that_they_start() {
        let size = WrapSize { row_width: 9, tab_width: 4 };
        let wrap = LineWrap::new("one two three".chars(), size, &mut |_| 1.0);
        assert_eq!([0, 7, 8, 13].map(|column| wrap.row_of(column)), [0, 0, 1, 1]);
    }
}
