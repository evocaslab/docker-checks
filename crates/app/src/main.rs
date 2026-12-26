//! `docker-checks`: check Dockerfiles and Compose files and report everything in one format.

mod compose;
mod discover;
mod external;
mod findings;
mod fix;
mod render;
mod settings;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use clap::{Parser, Subcommand, ValueEnum};
use docker_checks_core::policy::Usage;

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
    /// Check Compose files as `docker compose config` merges them. Exit codes as for `check`.
    Compose(ComposeCheck),
    /// List the rules and whether each is on.
    Rules {
        /// The config file; `./docker-checks.toml` when it exists.
        #[arg(long)]
        config: Option<PathBuf>,
        /// Print the rules page in Markdown.
        #[arg(long)]
        markdown: bool,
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
    /// The Dockerfiles; every one in this folder and below that git does not ignore when none is named.
    files: Vec<PathBuf>,
    #[command(flatten)]
    report: Report,
    #[command(flatten)]
    without: Without,
}

#[derive(clap::Args)]
struct ComposeCheck {
    /// The Compose files of one combination, in order; without any, the declared combinations of the config, else
    /// the files `docker compose` would take here.
    files: Vec<PathBuf>,
    /// A profile that is on; without any, the check runs with none and with all.
    #[arg(long, value_name = "NAME")]
    profile: Vec<String>,
    /// How long one `docker compose config` may take.
    #[arg(long, value_name = "SECONDS", default_value_t = 20)]
    timeout: u64,
    #[command(flatten)]
    report: Report,
}

/// What both checks take.
#[derive(clap::Args)]
struct Report {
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

/// Write the safe fixes of `files`, or gather them as a patch. Returns the patch and whether a write failed.
fn apply(
    files: &[PathBuf],
    report: &Report,
    change: impl Fn(&Path) -> Option<fix::Change>,
) -> anyhow::Result<(String, bool)> {
    let mut patch = String::new();
    let mut unwritten = false;
    if !report.fix && !report.diff {
        return Ok((patch, unwritten));
    }
    for path in files {
        let Some(change) = change(path) else {
            continue;
        };
        if report.diff {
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
    Ok((patch, unwritten))
}

/// The output and exit code of one run.
fn answer(
    run: &findings::Run,
    report: Report,
    patch: String,
    unwritten: bool,
) -> anyhow::Result<(String, u8)> {
    let format = if report.json {
        Format::Json
    } else {
        report.format
    };
    let text = match format {
        Format::Text => render::text(run),
        Format::Json => {
            let subject = match report.subject {
                Some(subject) => subject,
                None => std::env::current_dir()?
                    .file_name()
                    .map_or_else(|| ".".to_owned(), |n| n.to_string_lossy().into_owned()),
            };
            render::json(run, &subject)?
        }
    };
    if report.diff {
        std::io::stderr().write_all(text.as_bytes())?;
        return Ok((patch, run.exit_code()));
    }
    let code = if unwritten { 2 } else { run.exit_code() };
    Ok((text, code))
}

fn check(args: Check) -> anyhow::Result<(String, u8)> {
    let Check {
        mut files,
        report,
        without,
    } = args;
    if files.is_empty() {
        let (found, listed) = discover::dockerfiles();
        files = found;
        if !listed {
            writeln!(
                std::io::stderr(),
                "docker-checks: git lists no files here, so only ./Dockerfile is checked; name the others"
            )?;
        }
    }
    let tools = external::Tools {
        buildx: !without.no_buildx,
        hadolint: !without.no_hadolint,
    };
    let (policy, config) = settings::policy(report.config.clone(), &report.skip)?;
    let (patch, unwritten) = apply(&files, &report, |path| fix::of(path, &policy))?;
    let run = findings::run(&files, tools, policy, config, report.subject.as_deref());
    answer(&run, report, patch, unwritten)
}

fn check_compose(args: ComposeCheck) -> anyhow::Result<(String, u8)> {
    let ComposeCheck {
        files,
        profile,
        timeout,
        report,
    } = args;
    let (policy, config) = settings::policy(report.config.clone(), &report.skip)?;
    let combinations = compose::combinations(files, profile, &policy)?;
    let (patch, unwritten) = apply(&compose::files(&combinations), &report, |path| {
        compose::fix(path, &policy)
    })?;
    let mut usage = Usage::default();
    let limit = Duration::from_secs(timeout);
    let results = compose::run(&combinations, &policy, &mut usage, limit);
    // No Dockerfile tool looks at a Compose file.
    let tools = external::Tools {
        buildx: true,
        hadolint: true,
    };
    let run = findings::finish(results, &usage, tools, policy, config);
    answer(&run, report, patch, unwritten)
}

fn run(cli: Cli) -> anyhow::Result<u8> {
    let (text, code) = match cli.command {
        Command::Check(args) => check(args)?,
        Command::Compose(args) => check_compose(args)?,
        Command::Rules { markdown: true, .. } => (docker_checks_core::markdown(), 0),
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
