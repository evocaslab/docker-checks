//! What a service may do to its host: privileged mode, the container engine's socket and added capabilities.
//! Nothing of the file is repeated: only the names of the capabilities listed here.
//!
//! Without interpolation Compose 5.8 gives a mount with a variable the type `volume`, so the type says nothing:
//! a source that starts with `/` after the defaults is a host path.

use serde_json::Value;

use super::{CAP_ADD, CAP_DROP, ENGINE_SOCKET, PRIVILEGED, Place, READ_ONLY, with_defaults};

/// Capabilities that reach the host, whatever else the service does.
const HOST_CAPABILITIES: [&str; 5] = [
    "ALL",
    "SYS_ADMIN",
    "SYS_MODULE",
    "SYS_RAWIO",
    "DAC_READ_SEARCH",
];

/// The socket files of Docker and Podman.
const SOCKETS: [&str; 2] = ["docker.sock", "podman.sock"];

/// How a mount gives the engine's socket to a container.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Socket {
    /// The socket file.
    Itself,
    /// A folder above it.
    Folder,
}

/// Something a service may do to its host, or does not give up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Right {
    Privileged,
    Mounted(Socket),
    ApiSocket,
    Adds(Vec<&'static str>),
    KeepsCapabilities,
    WritableRoot,
}

impl Right {
    /// Advice counts only where a service is run.
    pub const fn is_advice(&self) -> bool {
        matches!(self, Self::KeepsCapabilities | Self::WritableRoot)
    }

    /// The rule, where to report it, and what the service does.
    pub fn finding(&self) -> (&'static str, Place, String) {
        let (rule, place, what) = match self {
            Self::Privileged => (
                PRIVILEGED,
                Place::Attribute("privileged"),
                "runs privileged",
            ),
            Self::Mounted(Socket::Itself) => (
                ENGINE_SOCKET,
                Place::Attribute("volumes"),
                "mounts the container engine's socket",
            ),
            Self::Mounted(Socket::Folder) => (
                ENGINE_SOCKET,
                Place::Attribute("volumes"),
                "mounts a host folder that holds the container engine's socket",
            ),
            Self::ApiSocket => (
                ENGINE_SOCKET,
                Place::Attribute("use_api_socket"),
                "is given the container engine's socket by `use_api_socket`",
            ),
            Self::Adds(names) => {
                let what = format!("adds {}, which reaches the host", names.join(", "));
                return (CAP_ADD, Place::Attribute("cap_add"), what);
            }
            Self::KeepsCapabilities => (CAP_DROP, Place::Service, "drops no capability"),
            Self::WritableRoot => (
                READ_ONLY,
                Place::Service,
                "can write its whole root file system",
            ),
        };
        (rule, place, what.to_owned())
    }
}

/// The keys of a service that say what it may do.
#[derive(Debug, Default)]
pub struct Keys<'a> {
    pub privileged: Option<&'a Value>,
    pub volumes: &'a [Value],
    pub use_api_socket: Option<&'a Value>,
    pub cap_add: &'a [String],
    pub cap_drop: &'a [String],
    pub read_only: Option<&'a Value>,
    /// A provider runs the service: there is no container to harden.
    pub provided: bool,
}

/// What a service with these keys may do, in report order.
pub fn read(keys: &Keys<'_>) -> Vec<Right> {
    let privileged = on(keys.privileged);
    let added = host_capabilities(keys.cap_add);
    let contained = !keys.provided;
    [
        privileged.then_some(Right::Privileged),
        socket(keys.volumes).map(Right::Mounted),
        on(keys.use_api_socket).then_some(Right::ApiSocket),
        (!added.is_empty()).then_some(Right::Adds(added)),
        // A privileged container has every capability, whatever it drops.
        (contained && !privileged && keys.cap_drop.is_empty()).then_some(Right::KeepsCapabilities),
        (contained && !on(keys.read_only)).then_some(Right::WritableRoot),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Whether a key is on. A variable counts by its default.
pub fn on(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Bool(on)) => *on,
        Some(Value::String(text)) => with_defaults(text).trim().eq_ignore_ascii_case("true"),
        _ => false,
    }
}

/// The capabilities of `added` that reach the host.
pub fn host_capabilities(added: &[String]) -> Vec<&'static str> {
    let added: Vec<String> = added
        .iter()
        .map(|name| with_defaults(name).trim().to_ascii_uppercase())
        .collect();
    HOST_CAPABILITIES
        .into_iter()
        .filter(|known| {
            added
                .iter()
                .any(|name| name.strip_prefix("CAP_").unwrap_or(name) == *known)
        })
        .collect()
}

/// Whether a socket of an engine lies under this folder of the host.
fn holds_a_socket(path: &[&str]) -> bool {
    // `/var/run` is a link to `/run`.
    let path = match path {
        ["var", "run", rest @ ..] => [&["run"], rest].concat(),
        _ => path.to_vec(),
    };
    matches!(
        path.as_slice(),
        [] | ["var" | "run"]
            | ["run", "podman" | "user"]
            | ["run", "user", _]
            | ["run", "user", _, "podman"]
    )
}

/// The host path of one entry of `volumes`; `None` for a named or anonymous volume.
fn host_path(entry: &Value) -> Option<String> {
    let text = |key: &str| entry.get(key).and_then(Value::as_str);
    let (source, target) = (text("source"), text("target").unwrap_or_default());
    let whole = match entry {
        Value::String(short) => short.clone(),
        // A short string that Compose left unsplit: its target is not a path in the container.
        _ if !target.starts_with('/') || target.contains(':') => {
            source.map_or_else(|| target.to_owned(), |source| format!("{source}:{target}"))
        }
        _ => source?.to_owned(),
    };
    // The folder of the user's own sockets.
    let whole = whole
        .replace("${XDG_RUNTIME_DIR}", "/run/user/0")
        .replace("$XDG_RUNTIME_DIR", "/run/user/0");
    let whole = with_defaults(&whole);
    let path = whole.split(':').next()?;
    // A name of a volume has no `/`.
    path.starts_with('/').then(|| path.to_owned())
}

/// Whether one of the mounts gives the container the engine's socket; the socket itself wins over a folder.
pub fn socket(volumes: &[Value]) -> Option<Socket> {
    let mut folder = None;
    for path in volumes.iter().filter_map(host_path) {
        let parts: Vec<&str> = path
            .split('/')
            .filter(|part| !matches!(*part, "" | "."))
            .collect();
        if parts.last().is_some_and(|name| SOCKETS.contains(name)) {
            return Some(Socket::Itself);
        }
        if holds_a_socket(&parts) {
            folder = Some(Socket::Folder);
        }
    }
    folder
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{Socket, host_capabilities, on, socket};

    fn mount(source: &str) -> Option<Socket> {
        socket(&[json!({"type":"bind","source":source,"target":"/x"})])
    }

    #[test]
    fn the_socket_is_seen_by_its_name_and_over_a_folder() {
        for source in [
            "/var/run/docker.sock",
            "//var/run/docker.sock",
            "/run/podman/podman.sock",
            "${XDG_RUNTIME_DIR}/podman/podman.sock",
            "$XDG_RUNTIME_DIR/docker.sock",
            "${SOCK:-/var/run/docker.sock}",
            "/home/me/.docker/desktop/docker.sock",
        ] {
            assert_eq!(mount(source), Some(Socket::Itself), "{source}");
        }
        for source in [
            "/",
            "/var",
            "/var/run/",
            "/run",
            "/run/podman",
            "/run/user/1000",
            "${XDG_RUNTIME_DIR}",
            "${XDG_RUNTIME_DIR}/podman",
        ] {
            assert_eq!(mount(source), Some(Socket::Folder), "{source}");
        }
        for source in [
            "/var/lib/data",
            "/var/run/app",
            "/run/user/1000/app",
            "/srv/docker.sock.d",
            "${DATA}",
            "docker.sock",
            "data",
        ] {
            assert_eq!(mount(source), None, "{source}");
        }
    }

    #[test]
    fn short_and_unsplit_entries_are_read() {
        for entry in [
            json!("/var/run/docker.sock:/var/run/docker.sock:ro"),
            json!({"type":"volume","target":"${SOCK:-/var/run/docker.sock}:/var/run/docker.sock"}),
            json!({"type":"volume","source":"${SOCK:-/run/docker.sock}","target":"/s"}),
        ] {
            let found = socket(std::slice::from_ref(&entry));
            assert_eq!(found, Some(Socket::Itself), "{entry}");
        }
        for entry in [
            json!("data:/var/run/docker.sock"),
            json!({"type":"volume","source":"data","target":"/var/run"}),
            json!({"type":"tmpfs","target":"/run"}),
            Value::Null,
        ] {
            assert_eq!(socket(std::slice::from_ref(&entry)), None, "{entry}");
        }
    }

    #[test]
    #[expect(
        clippy::literal_string_with_formatting_args,
        reason = "Compose's variables, not Rust's"
    )]
    fn capabilities_and_switches_are_read_by_their_defaults() {
        let added = ["cap_sys_admin", "NET_ADMIN", "${CAP:-all}"].map(str::to_owned);
        assert_eq!(host_capabilities(&added), ["ALL", "SYS_ADMIN"]);
        assert_eq!(host_capabilities(&["CHOWN".to_owned()]), Vec::<&str>::new());
        assert!(on(Some(&json!(true))) && on(Some(&json!("${P:-true}"))));
        assert!(!on(Some(&json!("${P}"))) && !on(Some(&json!(false))) && !on(None));
    }
}
