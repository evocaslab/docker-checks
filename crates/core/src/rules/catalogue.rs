//! The one source of what each rule is: the command line, the records and `docs/rules.md` read it from here.

use std::fmt::Write;

use super::Rule;
use crate::compose;
use crate::policy::{Autofix, Basis, Entry, SKIP_NO_REASON, SKIP_UNUSED};

const SINCE: &str = "0.1.0";

macro_rules! best {
    ($anchor:literal) => {
        Basis::Sourced(concat!(
            "https://docs.docker.com/build/building/best-practices/#",
            $anchor
        ))
    };
}

/// A digest that only fills the examples.
macro_rules! digest {
    () => {
        "@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
    };
}
/// A runtime stage that breaks nothing.
macro_rules! app {
    () => {
        concat!(
            "FROM gcr.io/distroless/cc-debian13:nonroot",
            digest!(),
            "\n"
        )
    };
}
/// A build stage that breaks nothing.
macro_rules! build {
    () => {
        concat!("FROM debian:trixie-slim", digest!(), " AS build\n")
    };
}

/// The limits that make a service of an example break no Compose rule.
macro_rules! limits {
    () => {
        "    mem_limit: 256m\n    pids_limit: 100\n    logging:\n      driver: local\n"
    };
}
/// A service that breaks nothing, to be continued with more of its keys.
macro_rules! web {
    () => {
        concat!(
            "services:\n  web:\n    image: example.com/web:1\n",
            limits!()
        )
    };
}
/// A database that breaks nothing, without its health check.
macro_rules! db {
    () => {
        concat!("  db:\n    image: postgres:17\n", limits!())
    };
}

/// Every entry: the Dockerfile rules in report order, the Compose rules, then the rules about skips.
///
/// A Compose example is one file, or several, each under a `# file: <name>` line.
pub static CATALOGUE: [Entry; 24] = [
    Entry {
        id: "runtime-base",
        name: "minimal runtime base",
        what: "The last stage starts from an image other than scratch, distroless, Chainguard or a hardened image.",
        why: "A full distribution ships a shell and a package manager the app never needs.",
        bad: concat!("FROM debian:trixie-slim", digest!(), "\nUSER 10001\n"),
        good: concat!(app!(), "ENTRYPOINT [\"/app\"]\n"),
        fix: "Use distroless, scratch or Wolfi, or say why not: `# runtime-base: <reason>` above FROM.",
        autofix: Autofix::No,
        weight: 50,
        basis: best!("choose-the-right-base-image"),
        since: SINCE,
        options: &["also-minimal"],
    },
    Entry {
        id: "runtime-root",
        name: "no root at runtime",
        what: "The last stage runs as root: no USER, USER root or 0, or a USER from an ARG without a value.",
        why: "A process that escapes a root container is root.",
        bad: "FROM scratch\nENTRYPOINT [\"/app\"]\n",
        good: "FROM scratch\nUSER 10001:10001\nENTRYPOINT [\"/app\"]\n",
        fix: "Add `USER <uid>` or use a `:nonroot` tag.",
        autofix: Autofix::No,
        weight: 70,
        basis: best!("user"),
        since: SINCE,
        options: &[],
    },
    Entry {
        id: "runtime-shell-form",
        name: "exec form",
        what: "ENTRYPOINT or CMD of the last stage is in shell form.",
        why: "Minimal images have no shell, and in shell form signals do not reach the app.",
        bad: concat!(app!(), "ENTRYPOINT /app\n"),
        good: concat!(app!(), "ENTRYPOINT [\"/app\"]\n"),
        fix: "Use the exec form: `[\"/app\", \"arg\"]`.",
        autofix: Autofix::Unsafe,
        weight: 40,
        basis: Basis::Sourced("https://docs.docker.com/reference/dockerfile/#shell-and-exec-form"),
        since: SINCE,
        options: &[],
    },
    Entry {
        id: "runtime-healthcheck",
        name: "health check without a shell",
        what: "A HEALTHCHECK in a minimal image calls a shell, curl or wget.",
        why: "Minimal images have none of them, so the check always fails.",
        bad: concat!(app!(), "HEALTHCHECK CMD curl -f http://127.0.0.1/\n"),
        good: concat!(app!(), "HEALTHCHECK CMD [\"/app\", \"health\"]\n"),
        fix: "Call the app's own health command in exec form.",
        autofix: Autofix::No,
        weight: 50,
        basis: Basis::Judgment,
        since: SINCE,
        options: &[],
    },
    Entry {
        id: "runtime-install",
        name: "no install at runtime",
        what: "The last stage installs packages.",
        why: "Packages and their manager stay in the image as attack surface.",
        bad: concat!(app!(), "RUN apt-get install -y git\n"),
        good: concat!(build!(), "RUN apt-get install -y git\n", app!()),
        fix: "Install in a build stage and COPY the result.",
        autofix: Autofix::No,
        weight: 50,
        basis: Basis::Judgment,
        since: SINCE,
        options: &[],
    },
    Entry {
        id: "runtime-add-url",
        name: "no ADD from a URL",
        what: "The last stage adds a file from a URL.",
        why: "The download is not verified in the file and lands in the runtime image as it comes.",
        bad: concat!(app!(), "ADD https://example.com/tool /tool\n"),
        good: concat!(app!(), "COPY tool /tool\n"),
        fix: "Fetch and verify it in a build stage.",
        autofix: Autofix::No,
        weight: 60,
        basis: best!("add-or-copy"),
        since: SINCE,
        options: &[],
    },
    Entry {
        id: "build-cache-mount",
        name: "cache mount for dependency builds",
        what: "cargo build, fetch or chef cook, uv sync, pnpm install or fetch, or npm ci runs without that tool's \
               cache mount.",
        why: "Every change of a lockfile downloads and compiles everything again.",
        bad: concat!(build!(), "RUN cargo build --release\n", app!()),
        good: concat!(
            build!(),
            "RUN --mount=type=cache,target=/usr/local/cargo/registry cargo build --release\n",
            app!()
        ),
        fix: "Add `--mount=type=cache,target=<the tool's cache dir>` to the RUN.",
        autofix: Autofix::No,
        weight: 40,
        basis: Basis::Sourced("https://docs.docker.com/build/cache/optimize/#use-cache-mounts"),
        since: SINCE,
        options: &[],
    },
    Entry {
        id: "build-cargo-target-locked",
        name: "locked cargo target cache",
        what: "A cache mount of a cargo target dir has no sharing=locked.",
        why: "Two builds writing one target dir at the same time corrupt it.",
        bad: concat!(
            build!(),
            "RUN --mount=type=cache,target=/src/target cargo build\n",
            app!()
        ),
        good: concat!(
            build!(),
            "RUN --mount=type=cache,id=app-target,target=/src/target,sharing=locked cargo build\n",
            app!()
        ),
        fix: "Add `sharing=locked` to the target dir mount.",
        autofix: Autofix::Safe,
        weight: 60,
        basis: Basis::Sourced("https://docs.docker.com/reference/dockerfile/#run---mounttypecache"),
        since: SINCE,
        options: &[],
    },
    Entry {
        id: "build-cargo-target-id",
        name: "named cargo target cache",
        what: "A cache mount of a cargo target dir has no id.",
        why: "Without an id the target path names the cache, so unrelated builds with the same path share one.",
        bad: concat!(
            build!(),
            "RUN --mount=type=cache,target=/src/target,sharing=locked cargo build\n",
            app!()
        ),
        good: concat!(
            build!(),
            "RUN --mount=type=cache,id=app-target,target=/src/target,sharing=locked cargo build\n",
            app!()
        ),
        fix: "Add `id=<project>-target` to the target dir mount.",
        autofix: Autofix::Unsafe,
        weight: 40,
        basis: Basis::Sourced("https://docs.docker.com/reference/dockerfile/#run---mounttypecache"),
        since: SINCE,
        options: &[],
    },
    Entry {
        id: "build-base-pin",
        name: "pinned base",
        what: "An external image, a base or one named by COPY --from, has no tag with a digest.",
        why: "A moving tag changes the build without a change in the repository.",
        bad: concat!("FROM debian:trixie-slim AS build\n", app!()),
        good: concat!(build!(), app!()),
        fix: "Write `name:tag@sha256:<digest>`.",
        autofix: Autofix::No,
        weight: 60,
        basis: best!("pin-base-image-versions"),
        since: SINCE,
        options: &[],
    },
    Entry {
        id: "build-apt-docker-clean",
        name: "apt cache that stays",
        what: "A RUN mounts a cache on /var/cache/apt while the image's docker-clean setting is in place.",
        why: "docker-clean deletes the downloaded packages, so the cache stays empty.",
        bad: concat!(
            build!(),
            "RUN --mount=type=cache,target=/var/cache/apt apt-get install -y git\n",
            app!()
        ),
        good: concat!(
            build!(),
            "RUN rm -f /etc/apt/apt.conf.d/docker-clean\n",
            "RUN --mount=type=cache,target=/var/cache/apt apt-get install -y git\n",
            app!()
        ),
        fix: "First run `rm -f /etc/apt/apt.conf.d/docker-clean`.",
        autofix: Autofix::No,
        weight: 40,
        basis: Basis::Judgment,
        since: SINCE,
        options: &[],
    },
    Entry {
        id: compose::CONFIG,
        name: "every combination parses",
        what: "A declared combination of Compose files and profiles does not parse, or a service in it names a \
               service, network, volume, secret or config that is not there.",
        why: "A combination nobody runs every day breaks unnoticed until the day it is needed.",
        bad: concat!(web!(), "    depends_on: [cache]\n"),
        good: concat!(
            web!(),
            "    depends_on: [cache]\n  cache:\n    image: example.com/cache:1\n",
            limits!()
        ),
        fix: "Fix what the message points to: declare it, or give both services the same profile.",
        autofix: Autofix::No,
        weight: 70,
        basis: Basis::Sourced("https://docs.docker.com/reference/compose-file/profiles/"),
        since: SINCE,
        options: &["combinations"],
    },
    Entry {
        id: compose::MERGE_PORTS,
        name: "an override that adds a port",
        what: "In the merged model one host port is published twice, by one service or by two that run together, \
               or a port stays open on all addresses beside a narrower entry from another file.",
        why: "An override adds to `ports`; it replaces the list only with `!override`.",
        bad: concat!(
            "# file: compose.yaml\n",
            web!(),
            "    ports: [\"8080:80\"]\n# file: compose.override.yaml\nservices:\n  web:\n    ports: \
             [\"127.0.0.1:8080:80\"]\n"
        ),
        good: concat!(
            "# file: compose.yaml\n",
            web!(),
            "    ports: [\"8080:80\"]\n# file: compose.override.yaml\nservices:\n  web:\n    ports: !override \
             [\"127.0.0.1:8080:80\"]\n"
        ),
        fix: "Write `ports: !override` in the override, or remove the entry from the base file.",
        autofix: Autofix::No,
        weight: 60,
        basis: Basis::Sourced("https://docs.docker.com/reference/compose-file/merge/"),
        since: SINCE,
        options: &[],
    },
    Entry {
        id: compose::PORTS_OPEN,
        name: "a port open on every address",
        what: "A port is published without a host address. This is a warning: it does not fail the run. An explicit \
               `0.0.0.0` or `[::]` is taken as meant and raises nothing.",
        why: "Docker then opens it on every address of the host, past the rules of many host firewalls.",
        bad: concat!(web!(), "    ports: [\"8080:80\"]\n"),
        good: concat!(web!(), "    ports: [\"127.0.0.1:8080:80\"]\n"),
        fix: "Write `127.0.0.1:8080:80`, or `0.0.0.0:8080:80` when everyone is meant to reach it.",
        autofix: Autofix::No,
        weight: 20,
        basis: Basis::Sourced("https://docs.docker.com/engine/network/port-publishing/"),
        since: SINCE,
        options: &[],
    },
    Entry {
        id: compose::PRIVILEGED,
        name: "no privileged containers",
        what: "A service sets `privileged: true`.",
        why: "A privileged container gets every capability and the devices of the host, so what runs in it can take \
              the host over.",
        bad: concat!(web!(), "    privileged: true\n"),
        good: concat!(
            web!(),
            "    devices: [\"/dev/fuse\"]\n    cap_add: [NET_ADMIN]\n"
        ),
        fix: "Remove the line and give only what is needed, with `devices` and `cap_add`.",
        autofix: Autofix::No,
        weight: 90,
        basis: Basis::Sourced(
            "https://docs.docker.com/reference/cli/docker/container/run/#privileged",
        ),
        since: SINCE,
        options: &[],
    },
    Entry {
        id: compose::ENGINE_SOCKET,
        name: "no engine socket in a container",
        what: "A service mounts the socket of Docker or Podman, or a host folder that holds it (`/`, `/var`, \
               `/run`, `/var/run` and the like), or sets `use_api_socket`.",
        why: "Whoever reaches the socket can start any container on the host, so it is control of the host; a \
              read-only mount still carries requests.",
        bad: concat!(
            web!(),
            "    volumes: [\"/var/run/docker.sock:/var/run/docker.sock:ro\"]\n"
        ),
        good: concat!(web!(), "    volumes: [\"/var/run/web:/var/run/web\"]\n"),
        fix: "Remove the mount. A service that has to drive the engine gets a proxy that allows only the calls it \
              needs, or a skip with a reason, as does a mount of host files by an image whose user cannot open the socket.",
        autofix: Autofix::No,
        weight: 90,
        basis: Basis::Sourced(
            "https://docs.docker.com/engine/security/#docker-daemon-attack-surface",
        ),
        since: SINCE,
        options: &[],
    },
    Entry {
        id: compose::CAP_ADD,
        name: "no capability that reaches the host",
        what: "`cap_add` has `ALL`, `SYS_ADMIN`, `SYS_MODULE`, `SYS_RAWIO` or `DAC_READ_SEARCH`. Other additions, \
               such as `NET_ADMIN`, raise nothing.",
        why: "Each of these lets a process act on the host: mount file systems, load kernel modules, reach raw \
              devices or read any file.",
        bad: concat!(web!(), "    cap_add: [SYS_ADMIN]\n"),
        good: concat!(web!(), "    cap_add: [NET_BIND_SERVICE]\n"),
        fix: "Remove it, or name the narrower capability that the program needs.",
        autofix: Autofix::No,
        weight: 70,
        basis: Basis::Sourced(
            "https://docs.docker.com/engine/containers/run/#runtime-privilege-and-linux-capabilities",
        ),
        since: SINCE,
        options: &[],
    },
    Entry {
        id: compose::CAP_DROP,
        name: "drop the default capabilities",
        what: "A service has no `cap_drop`. This is a warning: it does not fail the run.",
        why: "Docker gives every container a set of capabilities, such as `NET_RAW` and `CHOWN`, that most \
              programs never use.",
        bad: web!(),
        good: concat!(web!(), "    cap_drop: [ALL]\n"),
        fix: "Add `cap_drop: [ALL]`, then `cap_add` what the service turns out to need.",
        autofix: Autofix::No,
        weight: 20,
        basis: Basis::Sourced(
            "https://cheatsheetseries.owasp.org/cheatsheets/Docker_Security_Cheat_Sheet.html",
        ),
        since: SINCE,
        options: &[],
    },
    Entry {
        id: compose::READ_ONLY,
        name: "a read-only root file system",
        what: "A service does not set `read_only: true`. This is a warning: it does not fail the run.",
        why: "A program that was broken into can change its own files and add tools.",
        bad: web!(),
        good: concat!(web!(), "    read_only: true\n    tmpfs: [/tmp]\n"),
        fix: "Set `read_only: true` and give the paths it writes a volume or a `tmpfs`.",
        autofix: Autofix::No,
        weight: 20,
        basis: Basis::Sourced(
            "https://cheatsheetseries.owasp.org/cheatsheets/Docker_Security_Cheat_Sheet.html",
        ),
        since: SINCE,
        options: &[],
    },
    Entry {
        id: compose::LIMITS,
        name: "limits for long-running services",
        what: "A service that keeps running has no memory limit, no process limit or no cap on its log size.",
        why: "One leaking or forking service, or one growing log, takes the whole host with it.",
        bad: "services:\n  web:\n    image: example.com/web:1\n",
        good: web!(),
        fix: "Set `mem_limit`, `pids_limit` and `logging` with the `local` driver or `max-size`; name a job that runs \
              once with `restart: \"no\"` or the option `one-shot`. A service in only the `never` profile (option \
              `off-profiles`) is left out.",
        autofix: Autofix::No,
        weight: 40,
        basis: Basis::Sourced("https://docs.docker.com/engine/logging/drivers/json-file/"),
        since: SINCE,
        options: &["one-shot", "off-profiles"],
    },
    Entry {
        id: compose::READY,
        name: "wait for a ready database",
        what: "A service depends on a database without `condition: service_healthy`, or that database has no \
               health check in the model.",
        why: "A started database does not accept connections yet.",
        bad: concat!(web!(), "    depends_on: [db]\n", db!()),
        good: concat!(
            web!(),
            "    depends_on:\n      db:\n        condition: service_healthy\n",
            db!(),
            "    healthcheck:\n      test: [\"CMD\", \"pg_isready\"]\n"
        ),
        fix: "Give the database a `healthcheck` and depend on it with `condition: service_healthy`.",
        autofix: Autofix::No,
        weight: 50,
        basis: Basis::Sourced("https://docs.docker.com/compose/how-tos/startup-order/"),
        since: SINCE,
        options: &["databases"],
    },
    Entry {
        id: compose::OBSOLETE,
        name: "no ignored keys",
        what: "A Compose file has the top-level `version` key.",
        why: "Compose ignores it and warns, and it suggests that it picks the file format.",
        bad: concat!("version: \"3.8\"\n", web!()),
        good: web!(),
        fix: "Remove the line.",
        autofix: Autofix::Safe,
        weight: 30,
        basis: Basis::Sourced("https://docs.docker.com/reference/compose-file/version-and-name/"),
        since: SINCE,
        options: &[],
    },
    Entry {
        id: SKIP_NO_REASON,
        name: "a skip needs a reason",
        what: "A skip in a comment, in the config or on the command line gives no reason.",
        why: "An exception nobody can explain cannot be reviewed.",
        bad: "# docker-checks: ignore=runtime-root\nFROM scratch\n",
        good: "# docker-checks: ignore=runtime-root binds a privileged port\nFROM scratch\n",
        fix: "Add the reason after the rule id.",
        autofix: Autofix::No,
        weight: 50,
        basis: Basis::Judgment,
        since: SINCE,
        options: &[],
    },
    Entry {
        id: SKIP_UNUSED,
        name: "a skip that matches nothing",
        what: "A skip no longer matches any finding.",
        why: "A stale exception hides the next real finding at that place.",
        bad: "# docker-checks: ignore=runtime-root binds a privileged port\nFROM scratch\nUSER 10001\n",
        good: "FROM scratch\nUSER 10001\n",
        fix: "Remove the skip.",
        autofix: Autofix::No,
        weight: 40,
        basis: Basis::Judgment,
        since: SINCE,
        options: &[],
    },
];

/// The entry of a rule id.
#[must_use]
pub fn entry(id: &str) -> Option<&'static Entry> {
    CATALOGUE.iter().find(|entry| entry.id == id)
}

impl Rule {
    /// The catalogue entry.
    #[must_use]
    pub fn entry(self) -> &'static Entry {
        // The variants and the first entries share one order, which a test holds.
        let [first, ..] = &CATALOGUE;
        CATALOGUE.get(self as usize).unwrap_or(first)
    }
}

/// The catalogue as a Markdown page.
#[must_use]
pub fn markdown() -> String {
    let mut out = String::from(
        "# Rules\n\nGenerated by `docker-checks rules --markdown`; do not edit.\n\nEvery rule is on by default. \
         `docker-checks explain <id>` shows one, `docker-checks rules` lists them with their state, and \
         [configuration.md](configuration.md) says how to skip or change one. Two more rules watch the skips: \
         `skip-no-reason` and `skip-unused` (a skip that matches nothing any more).\n",
    );
    for entry in &CATALOGUE {
        let basis = match entry.basis {
            Basis::Sourced(link) => format!("[source]({link})"),
            Basis::Measured(what) => format!("measured: {what}"),
            Basis::Judgment => "judgment".to_owned(),
        };
        let options = if entry.options.is_empty() {
            String::new()
        } else {
            format!(", options: `{}`", entry.options.join("`, `"))
        };
        let language = if entry.id.starts_with("compose-") {
            "yaml"
        } else {
            "dockerfile"
        };
        // Writing into a `String` cannot fail.
        let _ = write!(
            out,
            "\n## {}\n\n**{}** (weight {}, basis: {basis}, auto-fix: {}, since {}{options})\n\n{}\n\n{}\n\nRaises it:\n\n\
             ```{language}\n{}```\n\nDoes not:\n\n```{language}\n{}```\n\nFix: {}\n",
            entry.id,
            entry.name,
            entry.weight,
            entry.autofix.name(),
            entry.since,
            entry.what,
            entry.why,
            entry.bad,
            entry.good,
            entry.fix
        );
    }
    out
}
