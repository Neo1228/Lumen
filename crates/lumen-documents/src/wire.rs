//! What goes over the pipes of a helper. Little-endian numbers, every length checked by the side
//! that reads it: the app takes nothing the helper says on trust.

use std::io::{self, Read, Write};

use crate::{Bitmap, Error, MAX_SIDE, PageSize};

/// Largest document handed to a helper.
pub(crate) const MAX_INPUT: usize = crate::MAX_PDF_BYTES;
/// Longest text in a frame: a title or the font families of an element.
const MAX_TEXT: usize = 4096;

/// What a helper is asked to do with the document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Task {
    /// Read an SVG document and draw it with this longest side.
    SvgOpen {
        foreground: [u8; 3],
        side: u32,
    },
    SvgDraw {
        foreground: [u8; 3],
        width: u32,
        height: u32,
    },
    PdfOpen,
    PdfPage {
        page: u32,
        size: PageSize,
    },
    #[cfg(any(test, feature = "test-support"))]
    Fail(crate::Fault, u32),
}

impl Task {
    fn numbers(self) -> [u32; 4] {
        let packed = |[r, g, b]: [u8; 3]| u32::from_le_bytes([r, g, b, 0]);
        match self {
            Self::SvgOpen { foreground, side } => [1, packed(foreground), side, 0],
            Self::SvgDraw {
                foreground,
                width,
                height,
            } => [2, packed(foreground), width, height],
            Self::PdfOpen => [3, 0, 0, 0],
            Self::PdfPage { page, size } => {
                let side = |pixels: u32| pixels.min(MAX_SIDE);
                [
                    4,
                    page,
                    size.dpi,
                    side(size.width) << 16 | side(size.height),
                ]
            }
            #[cfg(any(test, feature = "test-support"))]
            Self::Fail(fault, with) => [5, fault as u32, with, 0],
        }
    }

    /// The largest picture that answers this.
    pub(crate) fn most(self) -> (u32, u32) {
        let (width, height) = match self {
            Self::SvgOpen { side, .. } => (side, side),
            Self::SvgDraw { width, height, .. } => (width, height),
            Self::PdfPage { size, .. } => (size.width, size.height),
            Self::PdfOpen => (0, 0),
            #[cfg(any(test, feature = "test-support"))]
            Self::Fail(..) => (0, 0),
        };
        (width.min(MAX_SIDE), height.min(MAX_SIDE))
    }

    fn from_numbers([kind, a, b, c]: [u32; 4]) -> Option<Self> {
        let [red, green, blue, _] = a.to_le_bytes();
        let foreground = [red, green, blue];
        Some(match kind {
            1 => Self::SvgOpen {
                foreground,
                side: b,
            },
            2 => Self::SvgDraw {
                foreground,
                width: b,
                height: c,
            },
            3 => Self::PdfOpen,
            4 => Self::PdfPage {
                page: a,
                size: PageSize {
                    dpi: b,
                    width: c >> 16,
                    height: c & 0xffff,
                },
            },
            #[cfg(any(test, feature = "test-support"))]
            5 => Self::Fail(crate::Fault::ALL.into_iter().find(|f| *f as u32 == a)?, b),
            _ => return None,
        })
    }
}

/// What a helper answers; each task says what the numbers mean.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Reply {
    pub(crate) numbers: [u32; 3],
    pub(crate) text: String,
    pub(crate) bitmap: Option<Bitmap>,
}

/// A font the helper wants. Faces are named by the number the app gave them.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Ask {
    /// The face for these families, in order of preference.
    Select {
        families: Vec<String>,
        weight: u16,
        stretch: u8,
        style: u8,
    },
    /// A face with this character, other than the `used` ones.
    Fallback { c: char, used: Vec<u64> },
    /// The bytes of a face.
    Load { face: u64 },
}

/// One message from the helper.
#[derive(Debug)]
pub(crate) enum Message {
    /// The helper has taken on its limits and waits for its task.
    Ready,
    Font(Ask),
    Done(Result<Reply, Error>),
}

/// Nothing a program that is not the helper writes first.
const READY: u32 = u32::from_le_bytes(*b"\x05lum");

const ERRORS: [Error; 4] = [
    Error::Broken,
    Error::Password,
    Error::TooLarge,
    Error::TooDeep,
];

fn bad(what: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

fn put(out: &mut impl Write, numbers: &[u32]) -> io::Result<()> {
    numbers
        .iter()
        .try_for_each(|number| out.write_all(&number.to_le_bytes()))
}

fn take<const N: usize>(from: &mut impl Read) -> io::Result<[u32; N]> {
    let mut numbers = [0; N];
    for number in &mut numbers {
        let mut bytes = [0; 4];
        from.read_exact(&mut bytes)?;
        *number = u32::from_le_bytes(bytes);
    }
    Ok(numbers)
}

fn put_bytes(out: &mut impl Write, bytes: &[u8]) -> io::Result<()> {
    let length = u32::try_from(bytes.len()).map_err(|_| bad("too long"))?;
    put(out, &[length])?;
    out.write_all(bytes)
}

fn take_bytes(from: &mut impl Read, most: usize) -> io::Result<Vec<u8>> {
    let [length] = take(from)?;
    let length = length as usize;
    if length > most {
        return Err(bad("longer than allowed"));
    }
    take_exactly(from, length)
}

fn take_exactly(from: &mut impl Read, length: usize) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::with_capacity(length);
    from.take(length as u64).read_to_end(&mut bytes)?;
    if bytes.len() == length {
        Ok(bytes)
    } else {
        Err(io::ErrorKind::UnexpectedEof.into())
    }
}

fn take_text(from: &mut impl Read) -> io::Result<String> {
    String::from_utf8(take_bytes(from, MAX_TEXT)?).map_err(|_| bad("not text"))
}

pub(crate) fn put_task(out: &mut impl Write, task: Task, document: &[u8]) -> io::Result<()> {
    put(out, &task.numbers())?;
    put_bytes(out, document)?;
    out.flush()
}

pub(crate) fn take_task(from: &mut impl Read) -> io::Result<(Task, Vec<u8>)> {
    let task = Task::from_numbers(take(from)?).ok_or_else(|| bad("unknown task"))?;
    Ok((task, take_bytes(from, MAX_INPUT)?))
}

pub(crate) fn put_message(out: &mut impl Write, message: &Message) -> io::Result<()> {
    match message {
        Message::Ready => put(out, &[READY])?,
        Message::Done(Ok(reply)) => {
            put(out, &[0])?;
            put(out, &reply.numbers)?;
            put_bytes(out, reply.text.as_bytes())?;
            let picture = reply.bitmap.as_ref();
            let (width, height) = picture.map_or((0, 0), |p| (p.width, p.height));
            put(out, &[width, height])?;
            out.write_all(picture.map_or(&[], |picture| &picture.rgba))?;
        }
        Message::Done(Err(error)) => {
            let code = ERRORS.iter().position(|known| known == error);
            put(out, &[1, code.map_or(0, |code| code as u32)])?;
        }
        Message::Font(Ask::Select {
            families,
            weight,
            stretch,
            style,
        }) => {
            put(
                out,
                &[2, (*weight).into(), (*stretch).into(), (*style).into()],
            )?;
            put_bytes(out, families.join("\n").as_bytes())?;
        }
        Message::Font(Ask::Fallback { c, used }) => {
            let used: Vec<u32> = used.iter().filter_map(|u| u32::try_from(*u).ok()).collect();
            put(out, &[3, u32::from(*c), used.len() as u32])?;
            put(out, &used)?;
        }
        Message::Font(Ask::Load { face }) => {
            put(out, &[4, u32::try_from(*face).unwrap_or(u32::MAX)])?;
        }
    }
    out.flush()
}

/// The next message. An answer with a picture over `most` pixels wide and high is refused before
/// any of it is read.
pub(crate) fn take_message(from: &mut impl Read, most: (u32, u32)) -> io::Result<Message> {
    let [kind] = take(from)?;
    Ok(match kind {
        0 => Message::Done(Ok(take_reply(from, most)?)),
        1 => {
            let [code] = take(from)?;
            let error = ERRORS.get(code as usize).copied();
            Message::Done(Err(error.ok_or_else(|| bad("unknown error"))?))
        }
        2 => {
            let [weight, stretch, style] = take(from)?;
            let narrow = |number| u8::try_from(number).map_err(|_| bad("not a font"));
            Message::Font(Ask::Select {
                families: take_text(from)?.lines().take(32).map(Into::into).collect(),
                weight: u16::try_from(weight).map_err(|_| bad("not a font"))?,
                stretch: narrow(stretch)?,
                style: narrow(style)?,
            })
        }
        3 => {
            let [c, count] = take(from)?;
            if count > 1024 {
                return Err(bad("too many faces"));
            }
            let used = (0..count)
                .map(|_| take(from).map(|[face]| u64::from(face)))
                .collect::<io::Result<_>>()?;
            let c = char::from_u32(c).ok_or_else(|| bad("not a character"))?;
            Message::Font(Ask::Fallback { c, used })
        }
        READY => Message::Ready,
        4 => {
            let [face] = take(from)?;
            Message::Font(Ask::Load { face: face.into() })
        }
        _ => return Err(bad("unknown message")),
    })
}

fn take_reply(from: &mut impl Read, most: (u32, u32)) -> io::Result<Reply> {
    let numbers = take(from)?;
    let text = take_text(from)?;
    let [width, height] = take(from)?;
    if width > most.0 || height > most.1 {
        return Err(bad("the picture is larger than asked for"));
    }
    let bitmap = if width == 0 || height == 0 {
        None
    } else {
        Some(Bitmap {
            width,
            height,
            rgba: take_exactly(from, width as usize * height as usize * 4)?,
        })
    };
    Ok(Reply {
        numbers,
        text,
        bitmap,
    })
}

/// The answer to [`Ask::Select`] and [`Ask::Fallback`].
pub(crate) fn put_face(out: &mut impl Write, face: Option<u64>) -> io::Result<()> {
    let face = face.and_then(|face| u32::try_from(face).ok());
    put(out, &[face.unwrap_or(u32::MAX)])?;
    out.flush()
}

pub(crate) fn take_face(from: &mut impl Read) -> io::Result<Option<u64>> {
    let [face] = take(from)?;
    Ok((face != u32::MAX).then_some(face.into()))
}

/// The answer to [`Ask::Load`]: the face's place in its file, and the file.
pub(crate) fn put_font(out: &mut impl Write, font: Option<(&[u8], u32)>) -> io::Result<()> {
    let (bytes, index) = font.unwrap_or_default();
    put(out, &[index])?;
    put_bytes(out, bytes)?;
    out.flush()
}

pub(crate) fn take_font(from: &mut impl Read) -> io::Result<Option<(Vec<u8>, u32)>> {
    let [index] = take(from)?;
    let bytes = take_bytes(from, usize::MAX)?;
    Ok((!bytes.is_empty()).then_some((bytes, index)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOST: (u32, u32) = (MAX_SIDE, MAX_SIDE);

    #[test]
    fn a_helper_that_lies_about_sizes_is_an_error() {
        // A picture of 4 billion by 4 billion pixels, and one shorter than it says.
        for size in [[u32::MAX, u32::MAX], [4096, 4096]] {
            let mut said = Vec::new();
            put(&mut said, &[0, 0, 0, 0, 0]).expect("written");
            put(&mut said, &size).expect("written");
            assert!(
                take_message(&mut said.as_slice(), MOST).is_err(),
                "{size:?}"
            );
        }
        let mut long = Vec::new();
        put(&mut long, &[0, 0, 0, 0, u32::MAX]).expect("written");
        assert!(take_message(&mut long.as_slice(), MOST).is_err());
        assert!(take_message(&mut [9, 0, 0, 0].as_slice(), MOST).is_err());
    }

    #[test]
    fn a_picture_larger_than_asked_for_is_refused() {
        let picture = |width: u32, height: u32| {
            let bitmap = Bitmap {
                width,
                height,
                rgba: vec![0; (width * height * 4) as usize],
            };
            let reply = Reply {
                bitmap: Some(bitmap),
                ..Reply::default()
            };
            let mut said = Vec::new();
            put_message(&mut said, &Message::Done(Ok(reply))).expect("written");
            said
        };
        let task = Task::PdfPage {
            page: 1,
            size: PageSize::longest(200),
        };
        assert_eq!(task.most(), (200, 200));
        for (width, height, taken) in [(200, 141, true), (201, 1, false), (1, 201, false)] {
            let said = picture(width, height);
            let message = take_message(&mut said.as_slice(), task.most());
            assert_eq!(message.is_ok(), taken, "{width} by {height}");
        }
        let said = picture(1, 1);
        assert!(take_message(&mut said.as_slice(), Task::PdfOpen.most()).is_err());
    }

    #[test]
    fn tasks_and_answers_arrive_as_they_were_sent() {
        let task = Task::SvgDraw {
            foreground: [1, 2, 3],
            width: 4,
            height: 5,
        };
        let mut sent = Vec::new();
        put_task(&mut sent, task, b"abc").expect("written");
        let (taken, document) = take_task(&mut sent.as_slice()).expect("read");
        assert_eq!((taken, document.as_slice()), (task, &b"abc"[..]));
        let ask = Ask::Fallback {
            c: '\u{d55c}',
            used: vec![1, 7],
        };
        let mut sent = Vec::new();
        put_message(&mut sent, &Message::Font(ask.clone())).expect("written");
        assert!(
            matches!(take_message(&mut sent.as_slice(), MOST), Ok(Message::Font(got)) if got == ask)
        );
    }
}
