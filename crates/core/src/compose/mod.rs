//! Compose rules: the merged model of `docker compose config --format json` and the lines of the source files.
//! No IO: the command runs Compose and reads the files.

mod model;
mod ports;
mod rights;
mod source;

use std::collections::BTreeMap;

pub use model::{Model, Service};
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
/// A port published without a host address.
pub const PORTS_OPEN: &str = "compose-ports-open";

/// A privileged container.
pub const PRIVILEGED: &str = "compose-privileged";
/// A container that is given the engine's socket.
pub const ENGINE_SOCKET: &str = "compose-engine-socket";
/// An added capability that reaches the host.
pub const CAP_ADD: &str = "compose-cap-add";
/// A service that drops no capability.
pub const CAP_DROP: &str = "compose-cap-drop";
/// A service with a writable root file system.
pub const READ_ONLY: &str = "compose-read-only";

/// The rules whose findings are warnings: they do not fail a run.
pub const ADVICE: [&str; 3] = [PORTS_OPEN, CAP_DROP, READ_ONLY];

/// Every Compose rule, in report order.
pub const RULES: [&str; 11] = [
    CONFIG,
    MERGE_PORTS,
    PORTS_OPEN,
    PRIVILEGED,
    ENGINE_SOCKET,
    CAP_ADD,
    CAP_DROP,
    READ_ONLY,
    LIMITS,
    READY,
    OBSOLETE,
];
/// The rules that need the merged model.
pub const MODEL_RULES: [&str; 9] = [
    MERGE_PORTS,
    PORTS_OPEN,
    PRIVILEGED,
    ENGINE_SOCKET,
    CAP_ADD,
    CAP_DROP,
    READ_ONLY,
    LIMITS,
    READY,
];
/// The rules that a fragment of another file cannot be judged by: what it lacks may be there.
pub const WHOLE_SERVICE: [&str; 3] = [LIMITS, CAP_DROP, READ_ONLY];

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
    /// Advice and limits: profiles that mean a service is not run.
    pub off_profiles: &'a [String],
    /// Every service of the model is started together, whatever its profiles: the combination names them.
    pub together: bool,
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
        let off = service.only_in(options.off_profiles);
        if !off {
            for detail in ports::open(&service.ports) {
                found.push(Found {
                    rule: PORTS_OPEN,
                    service: name.clone(),
                    place: Place::Attribute("ports"),
                    detail: format!("`{name}` publishes {detail} on every address of the host"),
                });
            }
        }
        found.extend(rights(name, service, off));
        let missing = service.missing_limits();
        if !off && !one_shot && !missing.is_empty() {
            found.push(Found {
                rule: LIMITS,
                service: name.clone(),
                place: Place::Service,
                detail: format!("`{name}` has no {}", missing.join(", no ")),
            });
        }
    }
    found.extend(shared_ports(&model.services, options));
    found.extend(ready(&model.services, options));
    found
}

/// What a service may do to its host. A risk counts in every profile, advice where the service is run.
fn rights(name: &str, service: &Service, off: bool) -> impl Iterator<Item = Found> {
    service
        .rights
        .iter()
        .filter(move |right| !(off && right.is_advice()))
        .map(move |right| {
            let (rule, place, what) = right.finding();
            Found {
                rule,
                service: name.to_owned(),
                place,
                detail: format!("`{name}` {what}"),
            }
        })
}

/// Two services that run together and take one host port.
fn shared_ports(services: &BTreeMap<String, Service>, options: Options<'_>) -> Vec<Found> {
    let running: Vec<(&String, &Service)> = services
        .iter()
        .filter(|(_, service)| !service.only_in(options.off_profiles))
        .collect();
    let mut found = Vec::new();
    for (index, (first, one)) in running.iter().enumerate() {
        for (second, other) in running.iter().skip(index + 1) {
            if !(options.together || one.runs_with(other)) {
                continue;
            }
            for (a, b) in ports::shared(&one.ports, &other.ports) {
                found.push(Found {
                    rule: MERGE_PORTS,
                    service: (*second).clone(),
                    place: Place::Attribute("ports"),
                    detail: format!(
                        "`{second}` and `{first}` publish one host port, {b} and {a}; only one of them can start"
                    ),
                });
            }
        }
    }
    found
}

/// The variable after a `$`: its name, the operator with its text, and what follows. `None` when a brace stays
/// open.
fn variable(after: &str) -> Option<(&str, &str, &str)> {
    let name_end = |text: &str| {
        text.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(text.len())
    };
    let Some(body) = after.strip_prefix('{') else {
        let (name, tail) = after.split_at(name_end(after));
        return Some((name, "", tail));
    };
    let mut depth = 1_usize;
    let (end, _) = body.char_indices().find(|&(_, c)| {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        depth == 0
    })?;
    let (inside, tail) = body.split_at(end);
    let (name, operator) = inside.split_at(name_end(inside));
    Some((name, operator, tail.strip_prefix('}').unwrap_or(tail)))
}

/// The text with every variable replaced by its default, or by nothing.
fn with_defaults(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('$') {
        out.push_str(before);
        let Some((_, operator, tail)) = variable(after) else {
            rest = after;
            continue;
        };
        if let Some(default) = operator
            .strip_prefix(":-")
            .or_else(|| operator.strip_prefix('-'))
        {
            out.push_str(&with_defaults(default));
        }
        rest = tail;
    }
    out.push_str(rest);
    out
}

fn is_database(image: &str, extra: &[String]) -> bool {
    // `${DB_IMAGE:-postgres:17}` and `postgres:${TAG:-17}` name their defaults.
    let image = with_defaults(image);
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
                // Any other text is a value of the file, which is not repeated.
                let condition = ["service_started", "service_completed_successfully"]
                    .into_iter()
                    .find(|known| known == condition)
                    .unwrap_or("another condition");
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
    use super::{
        ADVICE, CAP_ADD, CAP_DROP, ENGINE_SOCKET, LIMITS, MERGE_PORTS, Model, Options, PRIVILEGED,
        READ_ONLY, READY, check, is_database,
    };

    fn rules(json: &str, merged: bool) -> Vec<(&'static str, String)> {
        let model = Model::parse(json.as_bytes()).unwrap();
        check(&model, merged, Options::default())
            .into_iter()
            .filter(|f| !ADVICE.contains(&f.rule))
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
    #[expect(
        clippy::literal_string_with_formatting_args,
        reason = "Compose's variables, not Rust's"
    )]
    fn a_database_image_with_variables_is_seen() {
        for image in [
            "postgres:${TAG:-17}",
            "${REGISTRY}/postgres:17",
            "${REGISTRY:-docker.io}/library/postgres:${TAG}",
            "${IMAGE:-postgres:${TAG:-17}}",
        ] {
            assert!(is_database(image, &[]), "{image}");
        }
        assert!(!is_database("${IMAGE}", &[]));
    }

    #[test]
    fn services_that_run_together_cannot_share_a_host_port() {
        let json = format!(
            r#"{{"services":{{
              "a":{{{CAPPED},"ports":["8080:80"]}},
              "b":{{{CAPPED},"ports":["8080:81"]}},
              "c":{{{CAPPED},"ports":["9000-9010:80"],"profiles":["x"]}},
              "d":{{{CAPPED},"ports":["9000-9010:80"]}},
              "e":{{{CAPPED},"ports":["7000:80"],"profiles":["x"]}},
              "f":{{{CAPPED},"ports":["7000:80"],"profiles":["y"]}}
            }}}}"#
        );
        assert_eq!(rules(&json, false), [(MERGE_PORTS, "b".to_owned())]);
    }

    #[test]
    fn a_risk_counts_in_every_profile_and_advice_where_a_service_runs() {
        let json = format!(
            r#"{{"services":{{
              "a":{{{CAPPED},"privileged":true,"volumes":["/var/run:/r"],"use_api_socket":true,
                    "profiles":["never"]}},
              "b":{{{CAPPED},"cap_add":["SYS_ADMIN"],"cap_drop":["ALL"],"read_only":true}},
              "c":{{{CAPPED}}},
              "d":{{{CAPPED},"provider":{{"type":"x"}}}}
            }}}}"#
        );
        let model = Model::parse(json.as_bytes()).unwrap();
        let off = ["never".to_owned()];
        let options = Options {
            off_profiles: &off,
            ..Options::default()
        };
        let found: Vec<(&str, String)> = check(&model, false, options)
            .into_iter()
            .map(|f| (f.rule, f.service))
            .collect();
        let expected = [
            (PRIVILEGED, "a"),
            (ENGINE_SOCKET, "a"),
            (ENGINE_SOCKET, "a"),
            (CAP_ADD, "b"),
            (CAP_DROP, "c"),
            (READ_ONLY, "c"),
        ]
        .map(|(rule, service)| (rule, service.to_owned()));
        assert_eq!(found, expected);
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
