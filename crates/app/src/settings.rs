//! The config file, the rule list and the explanation of one rule.

use std::fmt::Write;
use std::path::PathBuf;

use anyhow::{Context, bail};
use docker_checks_core::policy::{Basis, Config, Policy, RunSkip, SKIP_NO_REASON, SKIP_UNUSED};
use docker_checks_core::{CATALOGUE, entry};

use crate::external::Tool;

const CONFIG: &str = "docker-checks.toml";

/// A rule that can be turned off or skipped: an own one but not one about skips, or one of an external tool.
fn skippable(id: &str) -> bool {
    match id.split_once('/') {
        Some((source, rule)) => !rule.is_empty() && Tool::ALL.iter().any(|t| t.name() == source),
        None => entry(id).is_some() && id != SKIP_NO_REASON && id != SKIP_UNUSED,
    }
}

/// The policy of this run and the config file it read, if any.
pub fn policy(
    config: Option<PathBuf>,
    skips: &[String],
) -> anyhow::Result<(Policy, Option<PathBuf>)> {
    let found = config.or_else(|| Some(PathBuf::from(CONFIG)).filter(|path| path.is_file()));
    let config = match &found {
        Some(path) => {
            let name = path.display().to_string();
            let text = std::fs::read_to_string(path).context(name.clone())?;
            Config::parse(&text, |id| entry(id).map_or(&[], |e| e.options)).context(name)?
        }
        None => Config::default(),
    };
    let run = skips
        .iter()
        .map(|skip| {
            let (rule, reason) = skip
                .split_once(':')
                .map_or((skip.as_str(), None), |(rule, reason)| (rule, Some(reason)));
            RunSkip {
                rule: rule.to_owned(),
                reason: reason.map(str::to_owned),
            }
        })
        .collect();
    Ok((Policy::new(config, run, skippable)?, found))
}

/// One line per rule: id, weight, state and name.
pub fn list(config: Option<PathBuf>) -> anyhow::Result<String> {
    let (policy, _) = policy(config, &[])?;
    let mut out = String::new();
    for item in &CATALOGUE {
        // Writing into a `String` cannot fail.
        let _ = writeln!(
            out,
            "{:<26} {:>3}  {:<4}  fix: {:<6}  {}",
            item.id,
            item.weight,
            policy.describe(item.id),
            item.autofix.name(),
            item.name
        );
    }
    Ok(out)
}

/// The catalogue entry of one rule as text.
pub fn explain(id: &str) -> anyhow::Result<String> {
    let Some(item) = entry(id) else {
        bail!("no rule `{id}`; `docker-checks rules` lists them");
    };
    let basis = match item.basis {
        Basis::Sourced(link) => format!("sourced: {link}"),
        Basis::Measured(what) => format!("measured: {what}"),
        Basis::Judgment => "judgment".to_owned(),
    };
    let indent = |text: &str| format!("    {}\n", text.trim_end().replace('\n', "\n    "));
    Ok(format!(
        "{}: {}\n\nWhat: {}\nWhy: {}\nFix: {}\nAuto-fix: {}\nWeight: {}\nBasis: {basis}\nSince: {}\n\nRaises it:\n{}\n\
         Does not:\n{}",
        item.id,
        item.name,
        item.what,
        item.why,
        item.fix,
        item.autofix.name(),
        item.weight,
        item.since,
        indent(item.bad),
        indent(item.good),
    ))
}
