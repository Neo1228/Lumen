//! A helper that does not start is not the document's fault.

use lumen_documents::{Cancel, Error, load_pdf, use_helper_for_tests};

#[test]
fn a_program_that_is_no_helper_is_named_as_such() {
    // This test program takes the helper's arguments for the names of tests, and ends.
    use_helper_for_tests(std::env::current_exe().unwrap_or_default());
    let result = load_pdf(b"%PDF-1.7".to_vec(), &Cancel::default());
    assert_eq!(result.map(|_| ()), Err(Error::Unavailable));
}
