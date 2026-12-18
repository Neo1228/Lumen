//! Number scanning shared by `viewBox`, `transform` and path data.

pub(super) struct NumberScanner<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> NumberScanner<'a> {
    pub(super) fn new(s: &'a str) -> Self {
        Self {
            bytes: s.as_bytes(),
            pos: 0,
        }
    }

    fn skip(&mut self) {
        while self.pos < self.bytes.len()
            && (self.bytes[self.pos].is_ascii_whitespace() || self.bytes[self.pos] == b',')
        {
            self.pos += 1;
        }
    }

    pub(super) fn next(&mut self) -> Option<f32> {
        loop {
            self.skip();
            if self.pos >= self.bytes.len() {
                return None;
            }
            // Skip arbitrary punctuation separators other than a number start.
            let b = self.bytes[self.pos];
            if b.is_ascii_digit() || b == b'+' || b == b'-' || b == b'.' {
                break;
            }
            self.pos += 1;
        }
        scan_number(self.bytes, &mut self.pos)
    }
}

pub(super) fn scan_number(bytes: &[u8], pos: &mut usize) -> Option<f32> {
    let len = bytes.len();
    let mut i = *pos;
    while i < len && (bytes[i].is_ascii_whitespace() || bytes[i] == b',') {
        i += 1;
    }
    let start = i;
    if i < len && (bytes[i] == b'+' || bytes[i] == b'-') {
        i += 1;
    }
    let mut digits = 0;
    while i < len && bytes[i].is_ascii_digit() {
        i += 1;
        digits += 1;
    }
    if i < len && bytes[i] == b'.' {
        i += 1;
        while i < len && bytes[i].is_ascii_digit() {
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return None;
    }
    if i < len && (bytes[i] == b'e' || bytes[i] == b'E') {
        let mut j = i + 1;
        if j < len && (bytes[j] == b'+' || bytes[j] == b'-') {
            j += 1;
        }
        let exp_start = j;
        while j < len && bytes[j].is_ascii_digit() {
            j += 1;
        }
        if j > exp_start {
            i = j;
        }
    }
    let text = std::str::from_utf8(&bytes[start..i]).ok()?;
    let value = text.parse::<f32>().ok()?;
    if !value.is_finite() {
        return None;
    }
    *pos = i;
    Some(value)
}
