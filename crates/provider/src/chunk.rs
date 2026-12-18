//! Typed, borrowing parse of an OpenAI-style stream chunk (the hot path: one per token).
//!
//! `serde_json::Value` per chunk allocated a tree of `String`s and maps for fields that are
//! read once and dropped; here `content` and `reasoning` borrow from the payload and only the
//! rare `error` and `usage` objects become a `Value`. Any shape this does not model (a
//! non-array `choices`, a non-object payload, ...) fails the typed parse, and the caller falls
//! back to the `Value` reader, so odd payloads behave exactly as before.

use std::borrow::Cow;
use std::fmt;

use serde::Deserialize;
use serde::de::{self, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::Value;

/// The fields of a chunk that matter; everything else is skipped without allocating.
#[derive(Debug, Deserialize)]
pub(crate) struct Chunk<'a> {
    pub(crate) error: Option<Value>,
    pub(crate) usage: Option<Value>,
    #[serde(borrow, default)]
    pub(crate) choices: Vec<Choice<'a>>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Choice<'a> {
    #[serde(borrow)]
    pub(crate) delta: Option<Delta<'a>>,
    #[serde(borrow)]
    pub(crate) message: Option<Delta<'a>>,
}

/// A streamed `delta` or a complete `message`.
#[derive(Debug, Deserialize)]
pub(crate) struct Delta<'a> {
    #[serde(borrow, default)]
    pub(crate) content: Text<'a>,
    #[serde(borrow, default)]
    pub(crate) reasoning_content: Text<'a>,
    #[serde(borrow, default)]
    pub(crate) reasoning: Text<'a>,
}

impl<'a> Delta<'a> {
    /// Reasoning text: `reasoning_content`, or the `reasoning` alias when that key is absent; empty
    /// is absent.
    pub(crate) fn reasoning(&self) -> Option<&str> {
        let field = if self.reasoning_content.present {
            &self.reasoning_content
        } else {
            &self.reasoning
        };
        Some(field.as_str()).filter(|text| !text.is_empty())
    }
}

/// A string value, or the concatenated `text` of an array of `{"text": ...}` parts. Any other
/// JSON value reads as empty text, like `wire::content_text` on a `Value`.
#[derive(Debug, Default)]
pub(crate) struct Text<'a> {
    text: Cow<'a, str>,
    /// The key was in the payload (even as `null`), which `reasoning` aliasing depends on.
    present: bool,
}

impl Text<'_> {
    pub(crate) fn as_str(&self) -> &str {
        &self.text
    }

    pub(crate) fn into_string(self) -> String {
        self.text.into_owned()
    }

    fn found(text: Cow<'_, str>) -> Text<'_> {
        Text {
            text,
            present: true,
        }
    }
}

macro_rules! ignore_scalars {
    ($ty:ty, $empty:expr) => {
        fn visit_bool<E: de::Error>(self, _: bool) -> Result<$ty, E> {
            Ok($empty)
        }
        fn visit_i64<E: de::Error>(self, _: i64) -> Result<$ty, E> {
            Ok($empty)
        }
        fn visit_u64<E: de::Error>(self, _: u64) -> Result<$ty, E> {
            Ok($empty)
        }
        fn visit_f64<E: de::Error>(self, _: f64) -> Result<$ty, E> {
            Ok($empty)
        }
        fn visit_unit<E: de::Error>(self) -> Result<$ty, E> {
            Ok($empty)
        }
        fn visit_none<E: de::Error>(self) -> Result<$ty, E> {
            Ok($empty)
        }
        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<$ty, A::Error> {
            while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
            Ok($empty)
        }
    };
}

impl<'de: 'a, 'a> Deserialize<'de> for Text<'a> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct TextVisitor;
        impl<'de> Visitor<'de> for TextVisitor {
            type Value = Text<'de>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a string, an array of text parts, or any value (read as empty)")
            }

            fn visit_borrowed_str<E: de::Error>(self, v: &'de str) -> Result<Text<'de>, E> {
                Ok(Text::found(Cow::Borrowed(v)))
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Text<'de>, E> {
                Ok(Text::found(Cow::Owned(v.to_owned())))
            }

            fn visit_string<E: de::Error>(self, v: String) -> Result<Text<'de>, E> {
                Ok(Text::found(Cow::Owned(v)))
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Text<'de>, A::Error> {
                let mut joined = String::new();
                while let Some(part) = seq.next_element::<Part<'de>>()? {
                    joined.push_str(&part.0);
                }
                Ok(Text::found(Cow::Owned(joined)))
            }

            ignore_scalars!(Text<'de>, Text::found(Cow::Borrowed("")));
        }
        deserializer.deserialize_any(TextVisitor)
    }
}

/// `text` of one array part; a part that is not an object, or has no string `text`, is empty.
#[derive(Default)]
struct Part<'a>(Cow<'a, str>);

impl<'de: 'a, 'a> Deserialize<'de> for Part<'a> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct PartVisitor;
        impl<'de> Visitor<'de> for PartVisitor {
            type Value = Part<'de>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a content part")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Part<'de>, A::Error> {
                let mut text = Cow::Borrowed("");
                while let Some(key) = map.next_key::<Cow<'de, str>>()? {
                    if key == "text" {
                        text = map.next_value::<Text<'de>>()?.text;
                    } else {
                        map.next_value::<IgnoredAny>()?;
                    }
                }
                Ok(Part(text))
            }

            fn visit_str<E: de::Error>(self, _: &str) -> Result<Part<'de>, E> {
                Ok(Part::default())
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Part<'de>, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(Part::default())
            }

            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Part<'de>, E> {
                Ok(Part::default())
            }
            fn visit_i64<E: de::Error>(self, _: i64) -> Result<Part<'de>, E> {
                Ok(Part::default())
            }
            fn visit_u64<E: de::Error>(self, _: u64) -> Result<Part<'de>, E> {
                Ok(Part::default())
            }
            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Part<'de>, E> {
                Ok(Part::default())
            }
            fn visit_unit<E: de::Error>(self) -> Result<Part<'de>, E> {
                Ok(Part::default())
            }
        }
        deserializer.deserialize_any(PartVisitor)
    }
}
