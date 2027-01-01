//! Editor behaviour from the key path to the disk.

mod background_buffers;
mod disk;
mod find;
mod large_files;
#[cfg(unix)]
mod large_memory;
mod selection;
mod split_and_save;
