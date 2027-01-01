//! The helper on its own, for the tests of this crate. Lumen starts itself as the helper.

fn main() {
    std::process::exit(lumen_documents::helper_main().unwrap_or(2));
}
