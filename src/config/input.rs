use std::collections::{BTreeMap, HashSet};
use std::net::{Ipv4Addr, Ipv6Addr};

use super::Project;

/// Parse the argument field using Microsoft CRT quoting rules, rejecting an
/// unmatched quote so a typo cannot quietly join two options. No shell expansion.
pub fn parse_args(text: &str) -> Result<Vec<String>, String> {
    if text.contains(['\0', '\n', '\r']) {
        return Err("Enter arguments on one line without null characters.".into());
    }
    let mut args = Vec::new();
    let mut chars = text.chars().peekable();
    while chars.peek().is_some() {
        if chars.next_if(|c| matches!(c, ' ' | '\t')).is_some() {
            continue;
        }
        let mut arg = String::new();
        let mut quoted = false;
        loop {
            let mut slashes = 0;
            while chars.next_if_eq(&'\\').is_some() {
                slashes += 1;
            }
            if chars.next_if_eq(&'"').is_some() {
                arg.extend(std::iter::repeat_n('\\', slashes / 2));
                if slashes % 2 == 1 || (quoted && chars.next_if_eq(&'"').is_some()) {
                    arg.push('"');
                } else {
                    quoted = !quoted;
                }
                continue;
            }
            arg.extend(std::iter::repeat_n('\\', slashes));
            match chars.next() {
                None => break,
                Some(' ' | '\t') if !quoted => break,
                Some(c) => arg.push(c),
            }
        }
        if quoted {
            return Err("Close the double quote in the arguments field.".into());
        }
        args.push(arg);
    }
    Ok(args)
}

/// Format arguments for a Windows executable, excluding the program name.
/// This quoting does not escape cmd.exe or PowerShell syntax.
pub fn format_args(args: &[String]) -> String {
    let mut text = String::new();
    for arg in args {
        if !text.is_empty() {
            text.push(' ');
        }
        if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
            text.push_str(arg);
            continue;
        }
        text.push('"');
        let mut slashes = 0;
        for ch in arg.chars() {
            if ch == '"' {
                text.extend(std::iter::repeat_n('\\', slashes + 1));
            }
            text.push(ch);
            slashes = if ch == '\\' { slashes + 1 } else { 0 };
        }
        // A trailing backslash must not escape the closing quote.
        text.extend(std::iter::repeat_n('\\', slashes));
        text.push('"');
    }
    text
}

/// Preserve everything after the first '=' literally, including whitespace.
pub fn parse_env(text: &str) -> Result<BTreeMap<String, String>, String> {
    let mut env = BTreeMap::new();
    for (index, line) in text.lines().enumerate() {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let (key, value) = line
            .split_once('=')
            .ok_or_else(|| format!("Use NAME=value on environment line {}.", index + 1))?;
        if env
            .insert(key.trim().to_owned(), value.to_owned())
            .is_some()
        {
            return Err(format!(
                "Repeated variable on environment line {}.",
                index + 1
            ));
        }
    }
    validate_env(&env)?;
    Ok(env)
}

pub(super) fn validate_env(env: &BTreeMap<String, String>) -> Result<(), String> {
    let mut keys = HashSet::new();
    for (key, value) in env {
        if key.is_empty()
            || key.contains('=')
            || key.starts_with('#')
            || key.chars().any(|c| c.is_control() || c.is_whitespace())
        {
            return Err(
                "Enter an environment variable name without spaces before each '='.".into(),
            );
        }
        if !keys.insert(key.to_uppercase()) {
            return Err("Variable names must be unique. Windows ignores capitalization.".into());
        }
        if value.contains(['\0', '\r', '\n']) {
            return Err("Enter each environment value on one line without null characters.".into());
        }
    }
    Ok(())
}

pub fn validate_url(url: &str) -> Result<(), String> {
    local_port(url)
        .map(|_| ())
        .ok_or_else(|| "Enter a local HTTP or HTTPS address such as http://localhost:3000.".into())
}

// An allowlist avoids browser-specific normalization of credentials, unusual
// numeric hosts, backslashes, and encoded separators. Never resolve a hostname.
fn local_port(url: &str) -> Option<Option<u16>> {
    if url.contains(['\\', '"', '<', '>'])
        || url.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    let (scheme, rest) = url.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    let suffix = if let Some(ipv6) = authority.strip_prefix('[') {
        let (address, suffix) = ipv6.split_once(']')?;
        if !address.parse::<Ipv6Addr>().ok()?.is_loopback() {
            return None;
        }
        suffix
    } else {
        let host = authority.split(':').next()?;
        if !host.eq_ignore_ascii_case("localhost") && !host.parse::<Ipv4Addr>().ok()?.is_loopback()
        {
            return None;
        }
        &authority[host.len()..]
    };
    if suffix.is_empty() {
        Some(None)
    } else {
        port(suffix.strip_prefix(':')?).map(Some)
    }
}

fn port(value: &str) -> Option<u16> {
    if value.bytes().all(|c| c.is_ascii_digit()) {
        value.parse().ok().filter(|n| *n > 0)
    } else {
        None
    }
}

impl Project {
    /// A browser shortcut can point at a reverse proxy or a different service.
    /// Show it as a hint only, without requiring the port to be free at launch.
    pub fn expected_port(&self) -> Option<u16> {
        self.launch_port()
            .or_else(|| local_port(&self.url).flatten())
    }

    /// Only explicit launch hints qualify for preflight checks. A framework's
    /// usual default may be overridden, or it may negotiate another free port.
    pub fn launch_port(&self) -> Option<u16> {
        for (index, arg) in self.args.iter().enumerate() {
            let next = self.args.get(index + 1).map(String::as_str);
            match arg.as_str() {
                "--port" => return next.and_then(port),
                "-p" if !self.program.to_ascii_lowercase().ends_with("cargo")
                    && !self.program.to_ascii_lowercase().ends_with("cargo.exe") =>
                {
                    return next.and_then(port);
                }
                "runserver" | "http.server" => {
                    if let Some(n) = next.and_then(|s| s.rsplit(':').next()).and_then(port) {
                        return Some(n);
                    }
                }
                _ => {
                    if let Some(value) = arg.strip_prefix("--port=") {
                        return port(value);
                    }
                }
            }
        }
        if let Some((_, value)) = self
            .env
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("PORT"))
        {
            return port(value);
        }
        None
    }
}
