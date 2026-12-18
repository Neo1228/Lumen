//! LSP positions: line + character, where "character" counts UTF-16 code units by default
//! (`PositionEncodingKind`, LSP 3.17). Servers may negotiate UTF-8 (bytes) or UTF-32 (scalars).

/// How a server counts the `character` of a position.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PositionEncoding {
    /// UTF-8 code units (bytes).
    Utf8,
    /// UTF-16 code units: what every server must support and the default.
    #[default]
    Utf16,
    /// Unicode scalar values.
    Utf32,
}

impl PositionEncoding {
    /// The wire name (`PositionEncodingKind`).
    pub const fn wire(self) -> &'static str {
        match self {
            Self::Utf8 => "utf-8",
            Self::Utf16 => "utf-16",
            Self::Utf32 => "utf-32",
        }
    }

    pub fn from_wire(name: &str) -> Option<Self> {
        match name {
            "utf-8" => Some(Self::Utf8),
            "utf-16" => Some(Self::Utf16),
            "utf-32" => Some(Self::Utf32),
            _ => None,
        }
    }

    /// Width of `ch` in this encoding's units.
    fn width(self, ch: char) -> usize {
        match self {
            Self::Utf8 => ch.len_utf8(),
            Self::Utf16 => ch.len_utf16(),
            Self::Utf32 => 1,
        }
    }

    /// Byte offset in `line` of position character `character`. A position inside a character
    /// (between the halves of a surrogate pair) rounds down to its start; past the end clamps.
    pub fn to_byte(self, line: &str, character: u32) -> usize {
        let mut units = 0usize;
        for (at, ch) in line.char_indices() {
            let next = units + self.width(ch);
            if next > character as usize || units >= character as usize {
                return at;
            }
            units = next;
        }
        line.len()
    }

    /// Position character of byte offset `byte` in `line` (rounded down to a character start).
    pub fn from_byte(self, line: &str, byte: usize) -> u32 {
        let end = byte.min(line.len());
        let mut units = 0usize;
        for (at, ch) in line.char_indices() {
            if at >= end {
                break;
            }
            units += self.width(ch);
        }
        u32::try_from(units).unwrap_or(u32::MAX)
    }
}

/// Where a document offset sits as (line, character) under `encoding`.
pub fn offset_to_position(text: &str, offset: usize, encoding: PositionEncoding) -> (u32, u32) {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    let line_start = text[..offset].rfind('\n').map_or(0, |i| i + 1);
    let line = text[..line_start].matches('\n').count();
    let character = encoding.from_byte(&text[line_start..], offset - line_start);
    (u32::try_from(line).unwrap_or(u32::MAX), character)
}

/// Document offset of a (line, character) position; clamps to the document and the line.
pub fn position_to_offset(
    text: &str,
    line: u32,
    character: u32,
    encoding: PositionEncoding,
) -> usize {
    let mut start = 0usize;
    for _ in 0..line {
        match text[start..].find('\n') {
            Some(i) => start += i + 1,
            None => return text.len(),
        }
    }
    let end = text[start..].find('\n').map_or(text.len(), |i| start + i);
    start + encoding.to_byte(&text[start..end], character)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emoji_count_two_utf16_units_but_one_scalar_and_four_bytes() {
        let line = "a😀b";
        assert_eq!(
            PositionEncoding::Utf16.to_byte(line, 3),
            5,
            "after the emoji"
        );
        assert_eq!(PositionEncoding::Utf16.from_byte(line, 5), 3);
        assert_eq!(PositionEncoding::Utf8.from_byte(line, 5), 5);
        assert_eq!(PositionEncoding::Utf32.from_byte(line, 5), 2);
        assert_eq!(
            PositionEncoding::Utf16.to_byte(line, 2),
            1,
            "inside the pair rounds down"
        );
        assert_eq!(
            PositionEncoding::Utf16.to_byte(line, 99),
            line.len(),
            "past the end clamps"
        );
        assert_eq!(PositionEncoding::Utf32.to_byte(line, 2), 5);
    }

    #[test]
    fn document_offsets_round_trip_across_lines_and_encodings() {
        let text = "é\n😀x\n\nlast";
        for encoding in [
            PositionEncoding::Utf8,
            PositionEncoding::Utf16,
            PositionEncoding::Utf32,
        ] {
            for (offset, _) in text
                .char_indices()
                .chain(std::iter::once((text.len(), ' ')))
            {
                let (line, ch) = offset_to_position(text, offset, encoding);
                assert_eq!(
                    position_to_offset(text, line, ch, encoding),
                    offset,
                    "{encoding:?} at {offset}"
                );
            }
        }
        assert_eq!(
            offset_to_position(text, text.find('x').unwrap_or(0), PositionEncoding::Utf16),
            (1, 2)
        );
        assert_eq!(
            position_to_offset(text, 9, 0, PositionEncoding::Utf16),
            text.len(),
            "line past the end"
        );
    }

    #[test]
    fn encoding_names_round_trip() {
        for e in [
            PositionEncoding::Utf8,
            PositionEncoding::Utf16,
            PositionEncoding::Utf32,
        ] {
            assert_eq!(PositionEncoding::from_wire(e.wire()), Some(e));
        }
        assert_eq!(PositionEncoding::from_wire("utf-7"), None);
    }
}
