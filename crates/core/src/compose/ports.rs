//! `ports` as Compose leaves them without interpolation: short strings and long mappings side by side.

use std::ops::RangeInclusive;

use serde_json::Value;

#[derive(Debug, PartialEq, Eq)]
struct Port {
    /// Empty for all addresses.
    ip: String,
    published: String,
    target: String,
    protocol: String,
}

/// Split at `:` outside `${…}` and `[…]`.
fn parts(text: &str) -> Vec<String> {
    let mut parts = vec![String::new()];
    let (mut depth, mut before) = (0_usize, ' ');
    for c in text.chars() {
        match c {
            '{' if before == '$' || depth > 0 => depth += 1,
            '[' => depth += 1,
            '}' | ']' => depth = depth.saturating_sub(1),
            _ => {}
        }
        before = c;
        if c == ':' && depth == 0 {
            parts.push(String::new());
        } else if let Some(last) = parts.last_mut() {
            last.push(c);
        }
    }
    parts
}

fn short(text: &str) -> Option<Port> {
    let (address, protocol) = match text.rsplit_once('/') {
        Some((address, protocol @ ("tcp" | "udp" | "sctp"))) => (address, protocol),
        _ => (text, "tcp"),
    };
    let mut parts = parts(address);
    let target = parts.pop()?;
    let published = parts.pop().unwrap_or_default();
    // An IPv6 address without brackets has `:` of its own.
    let ip = parts.join(":").trim_matches(['[', ']']).to_owned();
    Some(Port {
        ip,
        published,
        target,
        protocol: protocol.to_owned(),
    })
}

fn port(entry: &Value) -> Option<Port> {
    let text = |key: &str| match entry.get(key) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        _ => String::new(),
    };
    match entry {
        Value::String(line) => short(line),
        Value::Number(number) => short(&number.to_string()),
        Value::Object(_) => Some(Port {
            ip: text("host_ip"),
            published: text("published"),
            target: text("target"),
            protocol: Some(text("protocol"))
                .filter(|p| !p.is_empty())
                .unwrap_or_else(|| "tcp".to_owned()),
        }),
        _ => None,
    }
}

/// A part of a port as it may be printed: the names of variables without their defaults, and literal text only when
/// it has the shape of the part. Anything else is `…`, as it may be a secret.
fn masked(text: &str, literal: fn(char) -> bool) -> String {
    fn keep(out: &mut String, part: &str, literal: fn(char) -> bool) {
        if part.chars().all(literal) {
            out.push_str(part);
        } else {
            out.push('…');
        }
    }
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('$') {
        keep(&mut out, before, literal);
        let Some((name, _, tail)) = super::variable(after) else {
            out.push('…');
            return out;
        };
        if after.starts_with('{') {
            out.extend(["${", name, "}"]);
        } else {
            out.push('$');
            out.push_str(name);
        }
        rest = tail;
    }
    keep(&mut out, rest, literal);
    out
}

fn number(c: char) -> bool {
    c.is_ascii_digit() || c == '-'
}

fn address(c: char) -> bool {
    c.is_ascii_hexdigit() || matches!(c, '.' | ':' | '%')
}

impl Port {
    fn target(&self) -> String {
        masked(&self.target, number)
    }

    fn everywhere(&self) -> bool {
        matches!(self.ip.as_str(), "" | "0.0.0.0" | "::")
    }

    fn addresses_overlap(&self, other: &Self) -> bool {
        // the `:` of `${IP:-127.0.0.1}` says nothing about the family: its default does
        let ipv6 = |ip: &str| super::with_defaults(ip).contains(':');
        let covers = |wide: &str, ip: &str| match wide {
            "" => true,
            "0.0.0.0" => !ipv6(ip),
            "::" => ipv6(ip),
            _ => false,
        };
        self.ip == other.ip || covers(&self.ip, &other.ip) || covers(&other.ip, &self.ip)
    }

    fn shown(&self) -> String {
        let ip = match masked(&self.ip, address) {
            ip if ip.is_empty() => ip,
            ip if ip.contains(':') => format!("[{ip}]:"),
            ip => format!("{ip}:"),
        };
        let protocol = match self.protocol.as_str() {
            "tcp" => "",
            "udp" => "/udp",
            "sctp" => "/sctp",
            _ => "/…",
        };
        let published = match masked(&self.published, number) {
            // With an address the empty host port keeps its colon: `127.0.0.1::80`.
            published if published.is_empty() && ip.is_empty() => published,
            published => format!("{published}:"),
        };
        format!("`{ip}{published}{}{protocol}`", self.target())
    }
}

fn range(text: &str) -> Option<RangeInclusive<u32>> {
    let (from, to) = text.split_once('-').unwrap_or((text, text));
    Some(from.parse().ok()?..=to.parse().ok()?)
}

/// Both entries take the same host port. A range with one target takes any free port of it, so it takes none for
/// sure.
fn same_host_port(a: &Port, b: &Port) -> bool {
    let free = |port: &Port| {
        range(&port.published).is_some_and(|r| r.start() != r.end()) && !port.target.contains('-')
    };
    if free(a) || free(b) {
        return false;
    }
    if a.published == b.published {
        return true;
    }
    let taken = |port: &Port| range(&port.published);
    match (taken(a), taken(b)) {
        (Some(a), Some(b)) => a.start() <= b.end() && b.start() <= a.end(),
        _ => false,
    }
}

/// The entries with a host port.
fn published(entries: &[Value]) -> Vec<Port> {
    entries
        .iter()
        .filter_map(port)
        .filter(|p| !p.published.is_empty())
        .collect()
}

/// Host ports that two services both take, as shown.
pub(super) fn shared(one: &[Value], other: &[Value]) -> Vec<(String, String)> {
    let other = published(other);
    let mut found = Vec::new();
    for a in published(one) {
        for b in &other {
            if a.protocol == b.protocol && same_host_port(&a, b) && a.addresses_overlap(b) {
                found.push((a.shown(), b.shown()));
            }
        }
    }
    found
}

/// The entries without a host address, which Docker opens on all of them.
pub(super) fn open(entries: &[Value]) -> Vec<String> {
    entries
        .iter()
        .filter_map(port)
        .filter(|p| p.ip.is_empty())
        .map(|p| p.shown())
        .collect()
}

/// What is wrong with the ports of one service; `merged` adds what only a merge of files makes likely.
pub(super) fn doubled(entries: &[Value], merged: bool) -> Vec<String> {
    // an entry that takes any host port is still open on all addresses
    let ports: Vec<Port> = entries.iter().filter_map(port).collect();
    let mut found = Vec::new();
    for (index, first) in ports.iter().enumerate() {
        for second in ports.iter().skip(index + 1) {
            if first.protocol != second.protocol {
                continue;
            }
            let (a, b) = (first.shown(), second.shown());
            let taken = !first.published.is_empty() && !second.published.is_empty();
            if taken && same_host_port(first, second) && first.addresses_overlap(second) {
                found.push(format!(
                    "publishes a host port twice, {a} and {b}; an override adds to `ports`, use `ports: !override`"
                ));
            } else if merged
                && first.target == second.target
                && first.everywhere() != second.everywhere()
            {
                found.push(format!(
                    "publishes {} both as {a} and as {b}, so it stays open on all addresses; to replace the list use \
                     `ports: !override`",
                    first.target()
                ));
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{doubled, short};

    fn count(ports: &Value) -> usize {
        doubled(ports.as_array().unwrap(), false).len()
    }

    #[test]
    #[expect(
        clippy::literal_string_with_formatting_args,
        reason = "Compose's variables, not Rust's"
    )]
    fn short_syntax_keeps_variables_and_addresses_whole() {
        let port = short("127.0.0.1:${P:-8080}:80/udp").unwrap();
        assert_eq!(
            (
                port.ip.as_str(),
                port.published.as_str(),
                port.target.as_str()
            ),
            ("127.0.0.1", "${P:-8080}", "80")
        );
        assert_eq!(port.protocol, "udp");
        assert_eq!(short("[::1]:8080:80").unwrap().ip, "::1");
        assert_eq!(short("80").unwrap().published, "");
    }

    #[test]
    #[expect(
        clippy::literal_string_with_formatting_args,
        reason = "Compose's variables, not Rust's"
    )]
    fn shown_ports_hold_no_default_and_no_stray_text() {
        for (entry, shown) in [
            ("${P:-hunter2}:80", "`${P}:80`"),
            ("${IP:?hunter2}:8080:80", "`${IP}:8080:80`"),
            ("hunter2:${T-hunter2}/udp", "`…:${T}/udp`"),
            ("80$hunter:hunter2", "`80$hunter:…`"),
            ("${hunter2:80", "`…`"),
        ] {
            let found = super::open(&[json!(entry)]);
            let all = format!("{found:?}{}", short(entry).map_or_default(|p| p.shown()));
            assert!(!all.contains("hunter2"), "{all}");
            assert!(short(entry).is_some_and(|p| p.shown() == shown), "{all}");
        }
    }

    #[test]
    fn an_address_without_a_host_port_keeps_both_colons() {
        assert_eq!(short("127.0.0.1::80").unwrap().shown(), "`127.0.0.1::80`");
        assert_eq!(short("80").unwrap().shown(), "`80`");
    }

    #[test]
    fn one_host_port_twice_is_found_across_both_syntaxes() {
        assert_eq!(count(&json!(["8080:80", "127.0.0.1:8080:80"])), 1);
        assert_eq!(
            count(&json!(["8080:80", {"target": 81, "published": "8080"}])),
            1
        );
        assert_eq!(count(&json!(["8000-8002:8000-8002", "8001:9"])), 1);
    }

    #[test]
    fn a_port_left_open_by_a_merge_is_found_when_it_takes_any_host_port() {
        let ports = json!(["80", "127.0.0.1:8080:80"]);
        assert_eq!(doubled(ports.as_array().unwrap(), true).len(), 1);
        assert_eq!(count(&ports), 0);
    }

    #[test]
    fn the_family_of_an_address_with_a_default_is_that_of_the_default() {
        let ip = "${IP:-127.0.0.1}:8080:80";
        assert_eq!(count(&json!(["0.0.0.0:8080:80", ip])), 1);
        assert_eq!(count(&json!(["[::]:8080:80", ip])), 0);
    }

    #[test]
    fn different_addresses_protocols_and_free_ports_are_fine() {
        assert_eq!(count(&json!(["127.0.0.1:8080:80", "[::1]:8080:80"])), 0);
        assert_eq!(count(&json!(["8080:80", "8080:80/udp"])), 0);
        assert_eq!(count(&json!(["80", "80"])), 0);
        assert_eq!(count(&json!(["8000-8010:80", "8005:81"])), 0);
        assert_eq!(count(&json!(["8080:80", "9090:80"])), 0);
    }
}
