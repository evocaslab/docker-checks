//! The config file. Every rule is on unless it says otherwise, and unknown keys are errors.

use std::collections::BTreeMap;

use serde::Deserialize;

/// A config that cannot be used.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// Not TOML, or a key this tool does not know.
    #[error("line {0}: not TOML, a key this tool does not know, or a value of the wrong type")]
    Read(usize),
    /// A rule id nobody knows, or one that cannot be skipped.
    #[error("unknown rule id `{0}`, or a rule that cannot be skipped")]
    UnknownRule(String),
    /// An option the rule does not have.
    #[error("rule `{rule}` has no option `{option}`")]
    UnknownOption {
        /// The rule.
        rule: String,
        /// The key.
        option: String,
    },
}

/// The settings of one rule.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleConfig {
    /// `false` turns the rule off.
    pub enabled: Option<bool>,
    /// Why it is off or limited.
    pub reason: Option<String>,
    /// The paths it looks at; all when empty.
    #[serde(default)]
    pub paths: Vec<String>,
    /// Its options.
    #[serde(default)]
    pub options: BTreeMap<String, Vec<String>>,
}

/// A skip of one rule for some paths.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathSkip {
    /// The rule.
    pub rule: String,
    /// The paths, with `*` and `**`.
    pub path: String,
    /// Why.
    pub reason: Option<String>,
    /// The day it was added (`YYYY-MM-DD`).
    pub added: Option<String>,
}

/// The whole file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Per rule.
    #[serde(default)]
    pub rules: BTreeMap<String, RuleConfig>,
    /// Per path.
    #[serde(default)]
    pub skip: Vec<PathSkip>,
}

impl Config {
    /// Read the text of a config file; `options` lists the option keys of a rule.
    ///
    /// # Errors
    ///
    /// [`ConfigError`] for bad TOML, an unknown key or an unknown option.
    pub fn parse(
        text: &str,
        options: impl Fn(&str) -> &'static [&'static str],
    ) -> Result<Self, ConfigError> {
        // The parser's own message quotes the file, which may hold a secret: only the line is kept.
        let config: Self = toml::from_str(text).map_err(|error| {
            let start = error.span().map_or(0, |span| span.start);
            let lines = text.bytes().take(start).filter(|&b| b == b'\n').count();
            ConfigError::Read(lines + 1)
        })?;
        for (rule, settings) in &config.rules {
            for option in settings.options.keys() {
                if !options(rule).contains(&option.as_str()) {
                    return Err(ConfigError::UnknownOption {
                        rule: rule.clone(),
                        option: option.clone(),
                    });
                }
            }
        }
        Ok(config)
    }
}
