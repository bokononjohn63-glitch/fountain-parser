

use std::path::PathBuf;


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start:  usize,
    pub end: usize,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Self {
        debug_assert!(start <= end, "span start {start} exeeds")
    }
}