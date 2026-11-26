#![feature(once_cell_try)]
extern crate alloc;
mod engine;
pub mod service;
pub mod text;
pub(crate) use engine::{parser, patch, path_expansion, seek_sequence};
pub(crate) use service::operation;
