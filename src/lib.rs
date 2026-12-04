//! A recoverable parser for the Fountain screenplay markup language (v1.1).

#![forbid(unsafe_code)]

pub mod diagnostics;
pub mod display;
pub mod document;
pub mod elements;
pub mod paragraph;
pub mod parser;
pub mod source;
pub mod title_page;
