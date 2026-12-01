


use crate::source::Span;


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning"
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticKind {
    // Syntax present but wrong
    Malformed,
    // Construct opened but never closed
    Incomplete,
    // more than 1 interpretation
    Ambiguous,
}

impl DiagnosticKind {
    pub fn as_str(self) -> 
}



