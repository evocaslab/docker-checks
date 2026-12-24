//! `docker-checks-core`: read a Dockerfile and check it against the rules. No IO: text in, findings out.

mod parse;
pub mod policy;
mod rules;
mod shell;
mod vars;

pub use parse::{Dockerfile, Heredoc, Instruction, ParseError, parse};
pub use rules::{CATALOGUE, Edit, Finding, Rule, Scan, broken, entry, export, markdown, scan};
