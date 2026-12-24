//! `docker-checks`: check Dockerfiles and report everything in one format.

mod external;
mod findings;
mod render;

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};

use crate::findings::{Run, check_file};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Check Dockerfiles. Exit 0: clean; 1: findings; 2: a file or a tool could not be read or run.
    Check {
        /// The Dockerfiles; `./Dockerfile` when none is named.
        files: Vec<PathBuf>,
        /// Output format; `json` is one `check-result/1` record per line.
        #[arg(long, value_enum, default_value_t = Format::Text)]
        format: Format,
        /// The same as `--format json`.
        #[arg(long, conflicts_with = "format")]
        json: bool,
        /// The subject of the JSON records; the current directory's name by default.
        #[arg(long)]
        subject: Option<String>,
        /// Do not run `docker buildx build --check`.
        #[arg(long)]
        no_buildx: bool,
        /// Do not run hadolint.
        #[arg(long)]
        no_hadolint: bool,
    },
    /// Print the commands, exit codes and JSON record for a coding agent.
    AgentHelp,
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Text,
    Json,
}

const AGENT_HELP: &str = include_str!("agent-help.md");

fn run(cli: Cli) -> anyhow::Result<u8> {
    let Command::Check {
        mut files,
        format,
        json,
        subject,
        no_buildx,
        no_hadolint,
    } = cli.command
    else {
        std::io::stdout().write_all(AGENT_HELP.as_bytes())?;
        return Ok(0);
    };
    let format = if json { Format::Json } else { format };
    if files.is_empty() {
        files.push(PathBuf::from("Dockerfile"));
    }
    let tools = external::Tools {
        buildx: !no_buildx,
        hadolint: !no_hadolint,
    };
    let run = Run {
        files: files.iter().map(|file| check_file(file, tools)).collect(),
        tools,
    };
    let text = match format {
        Format::Text => render::text(&run),
        Format::Json => {
            let subject = match subject {
                Some(subject) => subject,
                None => std::env::current_dir()?
                    .file_name()
                    .map_or_else(|| ".".to_owned(), |n| n.to_string_lossy().into_owned()),
            };
            render::json(&run, &subject)?
        }
    };
    std::io::stdout().write_all(text.as_bytes())?;
    Ok(run.exit_code())
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            // A closed stderr leaves nothing to report to.
            drop(writeln!(std::io::stderr(), "docker-checks: {error:#}"));
            ExitCode::from(2)
        }
    }
}
