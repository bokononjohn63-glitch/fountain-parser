//! A recoverable parser for the Fountain screenplay markup language (v1.1).

#![forbid(unsafe_code)]

mod boneyard;
pub mod diagnostics;
pub mod display;
pub mod document;
pub mod elements;
mod emphasis;
mod inline;
pub mod json;
pub mod paragraph;
pub mod parser;
pub mod source;
pub mod title_page;
