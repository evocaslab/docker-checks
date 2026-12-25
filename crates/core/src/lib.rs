//! `docker-checks-core`: read a Dockerfile or a Compose model and check it against the rules. No IO: text in,
//! findings out.

pub mod compose;
mod parse;
pub mod policy;
mod rules;
mod shell;
mod vars;

pub use parse::{Dockerfile, Heredoc, Instruction, ParseError, parse};
pub use rules::{CATALOGUE, Edit, Finding, Rule, Scan, broken, entry, markdown, scan};
