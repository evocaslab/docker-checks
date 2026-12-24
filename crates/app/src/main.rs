//! `docker-checks`: check Dockerfiles and report everything in one format.

mod external;
mod findings;
mod fix;
mod render;
mod settings;

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};

/// `X.Y.Z (commit[-dirty])`.
const VERSION: &str = concat!(
    env!("CARGO_PKG_VERSION"),
    " (",
    env!("DOCKER_CHECKS_COMMIT"),
    ")"
);

#[derive(Parser)]
#[command(version = VERSION, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Check Dockerfiles. Exit 0: clean; 1: findings; 2: a file or a tool could not be read or run.
    Check(Check),
    /// List the rules and whether each is on.
    Rules {
        /// The config file; `./docker-checks.toml` when it exists.
        #[arg(long)]
        config: Option<PathBuf>,
        /// Print the rules page in Markdown.
        #[arg(long)]
        markdown: bool,
        /// Print the rules as one `rules-export/1` JSON document; the config is not part of it.
        #[arg(long, conflicts_with_all = ["markdown", "config"])]
        json: bool,
    },
    /// Print what one rule is: why, examples, fix, weight and basis.
    Explain {
        /// The rule id.
        id: String,
    },
    /// Print the commands, exit codes and JSON record for a coding agent.
    AgentHelp,
}

#[derive(clap::Args)]
struct Check {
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
    /// The config file; `./docker-checks.toml` when it exists.
    #[arg(long)]
    config: Option<PathBuf>,
    /// Skip a rule for this run; the reason is required.
    #[arg(long, value_name = "ID:REASON")]
    skip: Vec<String>,
    #[command(flatten)]
    without: Without,
    /// Write the safe fixes into the files, then check them.
    #[arg(long, conflicts_with = "diff")]
    fix: bool,
    /// Print the safe fixes as a diff and write nothing; the report goes to standard error.
    #[arg(long, conflicts_with_all = ["json", "format"])]
    diff: bool,
}

/// The external tools to leave out.
#[derive(clap::Args)]
struct Without {
    /// Do not run `docker buildx build --check`.
    #[arg(long)]
    no_buildx: bool,
    /// Do not run hadolint.
    #[arg(long)]
    no_hadolint: bool,
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Text,
    Json,
}

const AGENT_HELP: &str = include_str!("agent-help.md");

fn check(args: Check) -> anyhow::Result<(String, u8)> {
    let mut files = args.files;
    if files.is_empty() {
        files.push(PathBuf::from("Dockerfile"));
    }
    let tools = external::Tools {
        buildx: !args.without.no_buildx,
        hadolint: !args.without.no_hadolint,
    };
    let (policy, config) = settings::policy(args.config, &args.skip)?;
    let mut patch = String::new();
    let mut unwritten = false;
    if args.fix || args.diff {
        for path in &files {
            let Some(change) = fix::of(path, &policy) else {
                continue;
            };
            if args.diff {
                patch.push_str(&change.diff(path));
                continue;
            }
            let name = path.display();
            let said = match change.write(path) {
                Ok(()) => format!("{name}: fixed {} finding(s)", change.count),
                Err(error) => {
                    unwritten = true;
                    format!("{name}: not fixed, cannot write: {error}")
                }
            };
            writeln!(std::io::stderr(), "{said}")?;
        }
    }
    let run = findings::run(&files, tools, policy, config, args.subject.as_deref());
    let format = if args.json { Format::Json } else { args.format };
    let text = match format {
        Format::Text => render::text(&run),
        Format::Json => {
            let subject = match args.subject {
                Some(subject) => subject,
                None => std::env::current_dir()?
                    .file_name()
                    .map_or_else(|| ".".to_owned(), |n| n.to_string_lossy().into_owned()),
            };
            render::json(&run, &subject)?
        }
    };
    if args.diff {
        std::io::stderr().write_all(text.as_bytes())?;
        return Ok((patch, run.exit_code()));
    }
    let code = if unwritten { 2 } else { run.exit_code() };
    Ok((text, code))
}

fn run(cli: Cli) -> anyhow::Result<u8> {
    let (text, code) = match cli.command {
        Command::Check(args) => check(args)?,
        Command::Rules { markdown: true, .. } => (docker_checks_core::markdown(), 0),
        Command::Rules { json: true, .. } => (
            docker_checks_core::export("docker-checks", env!("CARGO_PKG_VERSION")),
            0,
        ),
        Command::Rules { config, .. } => (settings::list(config)?, 0),
        Command::Explain { id } => (settings::explain(&id)?, 0),
        Command::AgentHelp => (AGENT_HELP.to_owned(), 0),
    };
    std::io::stdout().write_all(text.as_bytes())?;
    Ok(code)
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
