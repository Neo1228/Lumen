//! Packed streams and pictures for the tests against a real helper.

use std::io::Write as _;

use crate::files::{file, stream};

pub(crate) fn deflate(data: &[u8]) -> Vec<u8> {
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(data).expect("compress");
    encoder.finish().expect("compress")
}

/// A document with one page of 100 by 100 points for each picture, drawn over the whole page.
/// A picture is its dictionary and its packed bytes.
pub(crate) fn pictures(pictures: &[(String, &[u8])]) -> Vec<u8> {
    let kids: String = (0..pictures.len())
        .map(|at| format!("{} 0 R ", 4 + at * 2))
        .collect();
    let mut objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        format!(
            "<< /Type /Pages /Kids [{kids}] /Count {} >>",
            pictures.len()
        )
        .into_bytes(),
        stream("", b"100 0 0 100 0 0 cm /I Do"),
    ];
    for (at, (dictionary, body)) in pictures.iter().enumerate() {
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Contents 3 0 R \
                 /Resources << /XObject << /I {} 0 R >> >> >>",
                5 + at * 2
            )
            .into_bytes(),
        );
        objects.push(stream(
            &format!("/Type /XObject /Subtype /Image {dictionary}"),
            body,
        ));
    }
    file(&objects)
}
