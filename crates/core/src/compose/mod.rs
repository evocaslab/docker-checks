//! Compose rules: the merged model of `docker compose config --format json` and the lines of the source files.
//! No IO: the command runs Compose and reads the files.

mod model;
mod ports;
mod redact;
mod source;

use std::collections::BTreeMap;

pub use model::{Model, Service};
pub use redact::redact;
pub use source::{Source, Version};

/// A combination of files and profiles does not parse.
pub const CONFIG: &str = "compose-config";
/// An override added to `ports` where it meant to replace.
pub const MERGE_PORTS: &str = "compose-merge-ports";
/// A long-running service without limits.
pub const LIMITS: &str = "compose-limits";
/// A database that is waited for without a health check.
pub const READY: &str = "compose-ready";
/// A key Compose ignores.
pub const OBSOLETE: &str = "compose-obsolete";

/// Every Compose rule, in report order.
pub const RULES: [&str; 5] = [CONFIG, MERGE_PORTS, LIMITS, READY, OBSOLETE];
/// The rules that need the merged model.
pub const MODEL_RULES: [&str; 3] = [MERGE_PORTS, LIMITS, READY];

/// Image names of databases; the last part of an image name, or more of it.
const DATABASES: [&str; 17] = [
    "postgres",
    "postgresql",
    "postgis",
    "pgvector",
    "timescaledb",
    "mysql",
    "mariadb",
    "percona",
    "mongo",
    "mongodb",
    "redis",
    "valkey",
    "clickhouse",
    "clickhouse-server",
    "cassandra",
    "cockroach",
    "mssql/server",
];

/// The options of the rules.
#[derive(Debug, Clone, Copy, Default)]
pub struct Options<'a> {
    /// `compose-limits`: services that run once and end.
    pub one_shot: &'a [String],
    /// `compose-ready`: more image names that are databases.
    pub databases: &'a [String],
}

/// Which line of which declaration a finding belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// The service, where it is first declared.
    Service,
    /// An attribute, where it is last declared.
    Attribute(&'static str),
}

/// A broken rule in a merged model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The rule id.
    pub rule: &'static str,
    /// The service.
    pub service: String,
    /// Where to report it.
    pub place: Place,
    /// What is wrong here. Names and ports only, never a value of the environment.
    pub detail: String,
}

/// Run the rules over one model; `merged` says whether it comes from more than one file.
#[must_use]
pub fn check(model: &Model, merged: bool, options: Options<'_>) -> Vec<Found> {
    let mut found = Vec::new();
    let waited = model.waited_to_end();
    for (name, service) in &model.services {
        for detail in ports::doubled(&service.ports, merged) {
            found.push(Found {
                rule: MERGE_PORTS,
                service: name.clone(),
                place: Place::Attribute("ports"),
                detail: format!("`{name}` {detail}"),
            });
        }
        let one_shot = service.runs_once()
            || waited.contains(name.as_str())
            || options.one_shot.contains(name);
        let missing = service.missing_limits();
        if !one_shot && !missing.is_empty() {
            found.push(Found {
                rule: LIMITS,
                service: name.clone(),
                place: Place::Service,
                detail: format!("`{name}` has no {}", missing.join(", no ")),
            });
        }
    }
    found.extend(ready(&model.services, options));
    found
}

fn is_database(image: &str, extra: &[String]) -> bool {
    // `${DB_IMAGE:-postgres:17}` names its default.
    let image = image
        .strip_prefix("${")
        .and_then(|rest| rest.strip_suffix('}'))
        .and_then(|rest| rest.split_once('-'))
        .map_or(image, |(_, default)| default);
    let name = image.split('@').next().unwrap_or_default();
    // A tag follows the last `/`; a `:` before it is a registry's port.
    let name = match name.rsplit_once(':') {
        Some((before, tag)) if !tag.contains('/') => before,
        _ => name,
    };
    DATABASES
        .into_iter()
        .chain(extra.iter().map(String::as_str))
        .any(|database| {
            name.strip_suffix(database)
                .is_some_and(|rest| rest.is_empty() || rest.ends_with('/'))
        })
}

fn ready(services: &BTreeMap<String, Service>, options: Options<'_>) -> Vec<Found> {
    let mut found = Vec::new();
    let mut unchecked = BTreeMap::new();
    for (name, service) in services {
        for (target, condition) in &service.depends_on {
            let Some(database) = services.get(target) else {
                continue;
            };
            let is = database
                .image
                .as_deref()
                .is_some_and(|image| is_database(image, options.databases));
            // A database image that is waited for to end is a job, such as a migration.
            if !is || condition == "service_completed_successfully" {
                continue;
            }
            if condition != "service_healthy" {
                found.push(Found {
                    rule: READY,
                    service: name.clone(),
                    place: Place::Attribute("depends_on"),
                    detail: format!(
                        "`{name}` waits for the database `{target}` with `{condition}`, not `service_healthy`"
                    ),
                });
            }
            if !database.healthcheck {
                unchecked.insert(target.clone(), name.clone());
            }
        }
    }
    found.extend(unchecked.into_iter().map(|(target, waiting)| Found {
        rule: READY,
        detail: format!(
            "the database `{target}`, which `{waiting}` waits for, has no health check"
        ),
        service: target,
        place: Place::Service,
    }));
    found
}

#[cfg(test)]
mod tests {
    use super::{LIMITS, MERGE_PORTS, Model, Options, READY, check};

    fn rules(json: &str, merged: bool) -> Vec<(&'static str, String)> {
        let model = Model::parse(json.as_bytes()).unwrap();
        check(&model, merged, Options::default())
            .into_iter()
            .map(|f| (f.rule, f.service))
            .collect()
    }

    const CAPPED: &str = r#""mem_limit":"1","pids_limit":10,"logging":{"driver":"local"}"#;

    #[test]
    fn limits_come_from_either_place_and_a_variable_counts() {
        let json = format!(
            r#"{{"services":{{
              "a":{{{CAPPED}}},
              "b":{{"deploy":{{"resources":{{"limits":{{"memory":"${{M}}","pids":5}}}}}},
                    "logging":{{"options":{{"max-size":"10m"}}}}}},
              "c":{{"mem_limit":0,"pids_limit":-1,"logging":{{"driver":"json-file"}}}},
              "d":{{"restart":"no"}},
              "e":{{}},
              "f":{{{CAPPED},"depends_on":{{"e":{{"condition":"service_completed_successfully"}}}}}}
            }}}}"#
        );
        assert_eq!(rules(&json, false), [(LIMITS, "c".to_owned())]);
    }

    #[test]
    fn a_database_is_waited_for_when_healthy_and_has_a_check() {
        let json = format!(
            r#"{{"services":{{
              "app":{{{CAPPED},"depends_on":{{"db":{{"condition":"service_started"}},
                                            "cache":{{"condition":"service_healthy"}},
                                            "web":{{"condition":"service_started"}}}}}},
              "db":{{{CAPPED},"image":"registry.example.com:5000/postgres:17",
                    "healthcheck":{{"test":["CMD","true"]}}}},
              "cache":{{{CAPPED},"image":"valkey/valkey@sha256:aa","healthcheck":{{"disable":true}}}},
              "web":{{{CAPPED},"image":"example/postgres-exporter"}}
            }}}}"#
        );
        assert_eq!(
            rules(&json, false),
            [(READY, "app".to_owned()), (READY, "cache".to_owned())]
        );
    }

    #[test]
    fn a_port_left_on_all_addresses_by_a_merge_is_found() {
        let json = format!(
            r#"{{"services":{{"a":{{{CAPPED},"ports":["8080:80","127.0.0.1:8081:80"]}}}}}}"#
        );
        assert_eq!(rules(&json, true), [(MERGE_PORTS, "a".to_owned())]);
        assert_eq!(rules(&json, false), []);
    }
}
