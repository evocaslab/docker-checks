//! The fields of the merged model that a rule reads, and no others: `environment`, `command` and the like are
//! never kept.
//!
//! Without interpolation Compose neither filters services by profile nor checks that references resolve, and it
//! leaves some short volume strings unsplit (seen with Compose 5.8). Both are done here.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::Value;

use super::rights::{self, Right};

/// The merged model.
#[derive(Debug, Clone, Default)]
pub struct Model {
    /// By service name.
    pub services: BTreeMap<String, Service>,
    networks: BTreeSet<String>,
    volumes: BTreeSet<String>,
    secrets: BTreeSet<String>,
    configs: BTreeSet<String>,
}

/// What the rules need of one service.
#[derive(Debug, Clone, Default)]
pub struct Service {
    /// The image, as written.
    pub image: Option<String>,
    /// The entries of `ports`, short or long.
    pub ports: Vec<Value>,
    /// Each service it depends on, with the condition.
    pub depends_on: Vec<(String, String)>,
    /// A health check is declared and not disabled.
    pub healthcheck: bool,
    /// What it may do to its host.
    pub(super) rights: Vec<Right>,
    optional: BTreeSet<String>,
    profiles: Vec<String>,
    runnable: bool,
    network_of: Option<String>,
    networks: Vec<String>,
    volumes: Vec<String>,
    secrets: Vec<String>,
    configs: Vec<String>,
    once: bool,
    limits: Has,
}

#[derive(Debug, Clone, Copy, Default)]
struct Has {
    memory: bool,
    processes: bool,
    logs: bool,
}

/// Only the names are read.
type Named = BTreeMap<String, Option<IgnoredAny>>;

#[derive(Default, Deserialize)]
struct RawModel {
    #[serde(default)]
    services: BTreeMap<String, RawService>,
    networks: Option<Named>,
    volumes: Option<Named>,
    secrets: Option<Named>,
    configs: Option<Named>,
}

#[derive(Default, Deserialize)]
struct RawService {
    image: Option<String>,
    build: Option<IgnoredAny>,
    provider: Option<IgnoredAny>,
    profiles: Option<Vec<String>>,
    ports: Option<Vec<Value>>,
    depends_on: Option<BTreeMap<String, Dependency>>,
    network_mode: Option<String>,
    networks: Option<Named>,
    volumes: Option<Vec<Value>>,
    secrets: Option<Vec<Value>>,
    configs: Option<Vec<Value>>,
    healthcheck: Option<Healthcheck>,
    privileged: Option<Value>,
    use_api_socket: Option<Value>,
    cap_add: Option<Vec<String>>,
    cap_drop: Option<Vec<String>>,
    read_only: Option<Value>,
    restart: Option<String>,
    mem_limit: Option<Value>,
    pids_limit: Option<Value>,
    deploy: Option<Deploy>,
    logging: Option<Logging>,
}

#[derive(Deserialize)]
struct Dependency {
    condition: Option<String>,
    required: Option<bool>,
}

#[derive(Deserialize)]
struct Healthcheck {
    disable: Option<bool>,
    // Only its shape is looked at: a command may hold a password.
    test: Option<Value>,
}

#[derive(Deserialize)]
struct Deploy {
    resources: Option<Resources>,
    restart_policy: Option<RestartPolicy>,
}

#[derive(Deserialize)]
struct Resources {
    limits: Option<Limits>,
}

#[derive(Deserialize)]
struct Limits {
    memory: Option<Value>,
    pids: Option<Value>,
}

#[derive(Deserialize)]
struct RestartPolicy {
    condition: Option<String>,
}

#[derive(Deserialize)]
struct Logging {
    driver: Option<String>,
    options: Option<BTreeMap<String, Value>>,
}

/// A limit that is set: not absent, not empty, not 0 and not -1 (unlimited). A variable counts.
fn set(value: Option<&Value>) -> bool {
    match value {
        Some(Value::String(text)) => !matches!(text.trim(), "" | "0" | "-1"),
        Some(Value::Number(number)) => number.as_f64().is_some_and(|n| n > 0.0),
        _ => false,
    }
}

/// Whether the log of a service cannot grow without end. Drivers that send the log elsewhere keep none here.
fn capped(logging: Option<&Logging>) -> bool {
    let Some(logging) = logging else { return false };
    let size = logging.options.as_ref().and_then(|o| o.get("max-size"));
    match logging.driver.as_deref() {
        // `local` rotates by default; `json-file`, the usual default, does not.
        Some("local") => size.is_none_or(|size| set(Some(size))),
        None | Some("json-file") => set(size),
        Some(_) => true,
    }
}

/// The named volume of one entry, if it names one.
fn named_volume(entry: &Value) -> Option<String> {
    let text = |key: &str| entry.get(key).and_then(Value::as_str);
    let (source, target) = (text("source"), text("target").unwrap_or_default());
    let whole = match entry {
        Value::String(short) => Some(short.clone()),
        // A short string that Compose left unsplit: its target is not a path in the container.
        _ if !target.starts_with('/') || target.contains(':') => Some(match source {
            Some(source) => format!("{source}:{target}"),
            None => target.to_owned(),
        }),
        _ => None,
    };
    let name = match &whole {
        Some(short) => short.split_once(':')?.0,
        None if text("type") == Some("volume") => source?,
        None => return None,
    };
    // A path or a variable is not a name.
    let plain = name.chars().next().is_some_and(char::is_alphanumeric)
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-'));
    // A single letter is a Windows drive.
    (plain && name.len() > 1).then(|| name.to_owned())
}

/// The names that `secrets` or `configs` of a service use.
fn sources(entries: Option<Vec<Value>>) -> Vec<String> {
    entries
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| entry.as_str().or_else(|| entry.get("source")?.as_str()))
        .filter(|name| !name.contains('$'))
        .map(str::to_owned)
        .collect()
}

impl From<RawService> for Service {
    fn from(raw: RawService) -> Self {
        let limits = raw
            .deploy
            .as_ref()
            .and_then(|d| d.resources.as_ref())
            .and_then(|r| r.limits.as_ref());
        let policy = raw
            .deploy
            .as_ref()
            .and_then(|d| d.restart_policy.as_ref())
            .and_then(|p| p.condition.as_deref());
        let healthcheck = raw.healthcheck.as_ref().is_some_and(|check| {
            let none = check
                .test
                .as_ref()
                .and_then(|test| test.get(0))
                .is_some_and(|first| first == "NONE");
            check.disable != Some(true) && check.test.is_some() && !none
        });
        let depends = raw.depends_on.unwrap_or_default();
        let volumes = raw.volumes.unwrap_or_default();
        Self {
            rights: rights::read(&rights::Keys {
                privileged: raw.privileged.as_ref(),
                volumes: &volumes,
                use_api_socket: raw.use_api_socket.as_ref(),
                cap_add: &raw.cap_add.unwrap_or_default(),
                cap_drop: &raw.cap_drop.unwrap_or_default(),
                read_only: raw.read_only.as_ref(),
                provided: raw.provider.is_some(),
            }),
            once: raw.restart.as_deref() == Some("no") || policy == Some("none"),
            limits: Has {
                memory: set(raw.mem_limit.as_ref()) || set(limits.and_then(|l| l.memory.as_ref())),
                processes: set(raw.pids_limit.as_ref())
                    || set(limits.and_then(|l| l.pids.as_ref())),
                logs: capped(raw.logging.as_ref()),
            },
            healthcheck,
            runnable: raw.image.is_some() || raw.build.is_some() || raw.provider.is_some(),
            image: raw.image,
            profiles: raw.profiles.unwrap_or_default(),
            ports: raw.ports.unwrap_or_default(),
            optional: depends
                .iter()
                .filter(|(_, on)| on.required == Some(false))
                .map(|(name, _)| name.clone())
                .collect(),
            depends_on: depends
                .into_iter()
                .map(|(name, on)| {
                    let condition = on.condition.unwrap_or_else(|| "service_started".to_owned());
                    (name, condition)
                })
                .collect(),
            network_of: raw
                .network_mode
                .and_then(|mode| mode.strip_prefix("service:").map(str::to_owned)),
            networks: raw.networks.unwrap_or_default().into_keys().collect(),
            volumes: volumes.iter().filter_map(named_volume).collect(),
            secrets: sources(raw.secrets),
            configs: sources(raw.configs),
        }
    }
}

impl Service {
    /// It says that it is not restarted.
    #[must_use]
    pub const fn runs_once(&self) -> bool {
        self.once
    }

    /// Every profile it has is one of `profiles`, so it runs only when one of them is on.
    #[must_use]
    pub fn only_in(&self, profiles: &[String]) -> bool {
        !self.profiles.is_empty() && self.profiles.iter().all(|p| profiles.contains(p))
    }

    /// One command can start both without naming two different profiles.
    #[must_use]
    pub fn runs_with(&self, other: &Self) -> bool {
        self.profiles.is_empty()
            || other.profiles.is_empty()
            || self.profiles.iter().any(|p| other.profiles.contains(p))
    }

    /// The limits it lacks.
    #[must_use]
    pub fn missing_limits(&self) -> Vec<&'static str> {
        [
            (self.limits.memory, "memory limit"),
            (self.limits.processes, "process limit"),
            (self.limits.logs, "log size cap"),
        ]
        .into_iter()
        .filter_map(|(has, what)| (!has).then_some(what))
        .collect()
    }
}

fn keys(named: Option<Named>) -> BTreeSet<String> {
    named.unwrap_or_default().into_keys().collect()
}

impl Model {
    /// Read the JSON of `docker compose config`; `None` when it is not that. No part of the input is repeated in an
    /// error.
    #[must_use]
    pub fn parse(json: &[u8]) -> Option<Self> {
        let raw: RawModel = serde_json::from_slice(json).ok()?;
        Some(Self {
            services: raw
                .services
                .into_iter()
                .map(|(name, service)| (name, service.into()))
                .collect(),
            networks: keys(raw.networks),
            volumes: keys(raw.volumes),
            secrets: keys(raw.secrets),
            configs: keys(raw.configs),
        })
    }

    /// The model with the services that run under `profiles`; `*` is every profile.
    #[must_use]
    pub fn active(&self, profiles: &[String]) -> Self {
        let mut model = self.clone();
        model.services.retain(|_, service| {
            service.profiles.is_empty()
                || service
                    .profiles
                    .iter()
                    .any(|p| profiles.iter().any(|on| on == p || on == "*"))
        });
        model
    }

    /// The services with nothing to run, as in a fragment that another file completes.
    #[must_use]
    pub fn fragments(&self) -> BTreeSet<String> {
        self.services
            .iter()
            .filter(|(_, service)| !service.runnable)
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// The references that nothing in this model answers, by service.
    #[must_use]
    pub fn broken_references(&self) -> Vec<(String, String)> {
        let mut found = Vec::new();
        for (name, service) in &self.services {
            let mut say = |what: String| found.push((name.clone(), format!("`{name}` {what}")));
            if !service.runnable {
                say("has neither `image` nor `build`".to_owned());
            }
            // A name with a variable is not known without interpolation. No name is quoted: it is a value.
            let missing =
                |target: &String| !target.contains('$') && !self.services.contains_key(target);
            let depended = service
                .depends_on
                .iter()
                .map(|(target, _)| target)
                .filter(|target| !service.optional.contains(*target));
            for (key, gone) in [
                ("depends_on", depended.filter(|t| missing(t)).count()),
                (
                    "network_mode",
                    service.network_of.iter().filter(|t| missing(t)).count(),
                ),
            ] {
                for _ in 0..gone {
                    say(format!(
                        "names a service under `{key}` that is not declared or is in a profile that is off"
                    ));
                }
            }
            for (kind, used, declared) in [
                ("network", &service.networks, &self.networks),
                ("volume", &service.volumes, &self.volumes),
                ("secret", &service.secrets, &self.secrets),
                ("config", &service.configs, &self.configs),
            ] {
                for target in used {
                    let known = declared.contains(target) || target.contains('$');
                    if !(known || kind == "network" && target == "default") {
                        say(format!(
                            "names a {kind} under `{kind}s` that is not declared"
                        ));
                    }
                }
            }
        }
        found
    }

    /// The services that another one waits for to end.
    #[must_use]
    pub fn waited_to_end(&self) -> BTreeSet<&str> {
        self.services
            .values()
            .flat_map(|service| &service.depends_on)
            .filter(|(_, condition)| condition == "service_completed_successfully")
            .map(|(name, _)| name.as_str())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::Model;

    #[test]
    fn profiles_pick_services_and_references_must_resolve() {
        let json = br#"{"services":{
            "web":{"build":{},"networks":{"nope":null,"default":null},"secrets":[{"source":"s"}],
                   "volumes":[{"target":"vv:/x","type":"volume"},{"source":"ww:/z","target":"ro","type":"bind"},
                              {"target":"/anon","type":"volume"},{"source":"${D}","target":"/y","type":"volume"}],
                   "depends_on":{"db":{},"gone":{"required":false}}},
            "db":{"image":"n","profiles":["a"]},
            "e":{}
        }}"#;
        let model = Model::parse(json).unwrap();
        let broken: Vec<String> = model
            .active(&[])
            .broken_references()
            .into_iter()
            .map(|b| b.1)
            .collect();
        assert_eq!(broken.len(), 6, "{broken:#?}");
        assert!(broken.iter().any(|b| b.contains("under `depends_on`")));
        assert!(broken.iter().any(|b| b.contains("under `volumes`")));
        assert_eq!(model.active(&["*".to_owned()]).broken_references().len(), 5);
    }
}
