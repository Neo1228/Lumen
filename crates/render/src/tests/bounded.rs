//! Long-run renderer caches stay bounded: the shaped-text cache only holds the
//! texts of the current frame (old buffers are retained by generation), and
//! steady frames churn glyph uploads without growing it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]
