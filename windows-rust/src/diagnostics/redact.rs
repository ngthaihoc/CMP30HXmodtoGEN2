use serde_json::Value;

const EXEMPT_VERSION_FIELDS: &[&str] = &["driver_version", "os_version", "vbios_version"];
const PUBLIC_USER_DIRS: &[&str] = &["public", "default", "default user", "all users"];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RedactionContext {
    pub usernames: Vec<String>,
    pub hostnames: Vec<String>,
}

impl RedactionContext {
    pub fn new<I1, S1, I2, S2>(usernames: I1, hostnames: I2) -> Self
    where
        I1: IntoIterator<Item = S1>,
        S1: Into<String>,
        I2: IntoIterator<Item = S2>,
        S2: Into<String>,
    {
        Self {
            usernames: usernames
                .into_iter()
                .map(Into::into)
                .filter(|s| s.trim().len() >= 2)
                .collect(),
            hostnames: hostnames
                .into_iter()
                .map(Into::into)
                .filter(|s| s.trim().len() >= 2)
                .collect(),
        }
    }

    pub fn from_env() -> Self {
        let mut usernames = Vec::new();
        for key in ["USERNAME", "USER"] {
            if let Ok(val) = std::env::var(key) {
                let trimmed = val.trim();
                if trimmed.len() >= 2 && !trimmed.eq_ignore_ascii_case("system") {
                    usernames.push(trimmed.to_string());
                }
            }
        }
        let mut hostnames = Vec::new();
        for key in ["COMPUTERNAME", "HOSTNAME"] {
            if let Ok(val) = std::env::var(key) {
                let trimmed = val.trim();
                if trimmed.len() >= 2 {
                    hostnames.push(trimmed.to_string());
                }
            }
        }
        Self {
            usernames,
            hostnames,
        }
    }
}

pub fn redact_text(input: &str, ctx: &RedactionContext) -> String {
    let mut out = String::with_capacity(input.len());
    for (idx, line) in input.split('\n').enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        let trimmed_cr = line.strip_suffix('\r');
        let body = trimmed_cr.unwrap_or(line);
        let skip_ipv4 = line_is_exempt_version_field(body);
        let mut redacted = redact_windows_user_paths(body);
        if !skip_ipv4 {
            redacted = redact_ipv4(&redacted);
        }
        redacted = redact_identifiers(&redacted, ctx);
        out.push_str(&redacted);
        if trimmed_cr.is_some() {
            out.push('\r');
        }
    }
    out
}

pub fn redact_json_value(value: &mut Value, ctx: &RedactionContext) {
    redact_json_with_key(value, None, ctx);
}

fn redact_json_with_key(value: &mut Value, key: Option<&str>, ctx: &RedactionContext) {
    match value {
        Value::Object(map) => {
            for (k, v) in map.iter_mut() {
                redact_json_with_key(v, Some(k.as_str()), ctx);
            }
        }
        Value::Array(items) => {
            for item in items.iter_mut() {
                redact_json_with_key(item, key, ctx);
            }
        }
        Value::String(s) => {
            let skip_ipv4 = key.is_some_and(is_exempt_version_key) && is_pure_ascii_version(s);
            let mut next = redact_windows_user_paths(s);
            if !skip_ipv4 {
                next = redact_ipv4(&next);
            }
            if !skip_ipv4 {
                next = redact_identifiers(&next, ctx);
            }
            *s = next;
        }
        _ => {}
    }
}

fn is_exempt_version_key(key: &str) -> bool {
    let low = key.trim().to_ascii_lowercase();
    EXEMPT_VERSION_FIELDS.contains(&low.as_str())
}

fn is_pure_ascii_version(val: &str) -> bool {
    let trimmed = val.trim();
    !trimmed.is_empty() && trimmed.bytes().all(|b| b.is_ascii_digit() || b == b'.')
}

fn line_is_exempt_version_field(line: &str) -> bool {
    let trimmed = line.trim();
    for sep in [':', '='] {
        if let Some((raw_key, raw_val)) = trimmed.split_once(sep) {
            let key = raw_key.trim().trim_matches('"');
            if is_exempt_version_key(key) {
                let val = raw_val
                    .trim()
                    .trim_end_matches(',')
                    .trim_matches('"')
                    .trim();
                return is_pure_ascii_version(val);
            }
        }
    }
    false
}

/// Replaces `<drive>:\Users\<name>\` (and `/` variant) while preserving non-PII built-in dirs.
fn redact_windows_user_paths(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;

    while i < bytes.len() {
        if i + 9 <= bytes.len()
            && bytes[i].is_ascii_alphabetic()
            && bytes[i + 1] == b':'
            && (bytes[i + 2] == b'\\' || bytes[i + 2] == b'/')
        {
            let sep = bytes[i + 2];
            let marker = &bytes[i + 3..];
            if marker.len() >= 6
                && marker[..5].eq_ignore_ascii_case(b"users")
                && (marker[5] == b'\\' || marker[5] == b'/')
            {
                let name_start = i + 9;
                let mut name_end = name_start;
                while name_end < bytes.len()
                    && !matches!(
                        bytes[name_end],
                        b'\\' | b'/' | b' ' | b'\t' | b'"' | b'\'' | b',' | b';' | b')' | b']'
                    )
                {
                    name_end += 1;
                }
                let raw_name = &input[name_start..name_end];
                let sep_char = sep as char;
                if !raw_name.is_empty()
                    && !PUBLIC_USER_DIRS.contains(&raw_name.to_ascii_lowercase().as_str())
                {
                    out.push(bytes[i] as char);
                    out.push(':');
                    out.push(sep_char);
                    out.push_str("Users");
                    out.push(sep_char);
                    out.push_str("<REDACTED>");
                    i = name_end;
                    continue;
                }
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn redact_ipv4(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;

    while i < bytes.len() {
        let prev_ok = i == 0 || (!bytes[i - 1].is_ascii_alphanumeric() && bytes[i - 1] != b'.');
        if prev_ok && bytes[i].is_ascii_digit() {
            if let Some(end) = match_ipv4(bytes, i) {
                let next_ok = end == bytes.len()
                    || (!bytes[end].is_ascii_alphanumeric() && bytes[end] != b'.');
                if next_ok {
                    out.push_str("<IP>");
                    i = end;
                    continue;
                }
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn match_ipv4(bytes: &[u8], start: usize) -> Option<usize> {
    let mut idx = start;
    for octet_idx in 0..4 {
        let seg_start = idx;
        let mut val = 0u32;
        while idx < bytes.len() && bytes[idx].is_ascii_digit() {
            val = val * 10 + (bytes[idx] - b'0') as u32;
            idx += 1;
            if idx - seg_start > 3 {
                return None;
            }
        }
        if idx == seg_start || val > 255 {
            return None;
        }
        if octet_idx < 3 {
            if idx >= bytes.len() || bytes[idx] != b'.' {
                return None;
            }
            idx += 1;
        }
    }
    Some(idx)
}

fn redact_identifiers(input: &str, ctx: &RedactionContext) -> String {
    let mut rules: Vec<(&str, &str)> = Vec::new();
    for h in &ctx.hostnames {
        let t = h.trim();
        if t.len() >= 2 {
            rules.push((t, "<HOST>"));
        }
    }
    for u in &ctx.usernames {
        let t = u.trim();
        if t.len() >= 2 {
            rules.push((t, "<USER>"));
        }
    }
    rules.sort_by_key(|a| std::cmp::Reverse(a.0.len()));

    let mut cur = input.to_string();
    for (needle, replacement) in rules {
        cur = replace_case_insensitive_bounded(&cur, needle, replacement);
    }
    cur
}

fn replace_case_insensitive_bounded(input: &str, needle: &str, replacement: &str) -> String {
    let pat: Vec<char> = needle.to_lowercase().chars().collect();
    if pat.is_empty() {
        return input.to_string();
    }
    let orig: Vec<char> = input.chars().collect();
    let low: Vec<char> = orig.iter().flat_map(|c| c.to_lowercase()).collect();
    // Map each lowercased char position back to its source char index (handles 1->N expansion safely).
    let mut src_idx = Vec::with_capacity(low.len());
    for (idx, ch) in orig.iter().enumerate() {
        for _ in ch.to_lowercase() {
            src_idx.push(idx);
        }
    }
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    let mut emitted = 0usize;

    while i < low.len() {
        if i + pat.len() <= low.len() && low[i..i + pat.len()] == pat[..] {
            let left_ok = i == 0 || !low[i - 1].is_ascii_alphanumeric();
            let right_ok =
                i + pat.len() == low.len() || !low[i + pat.len()].is_ascii_alphanumeric();
            if left_ok && right_ok {
                let start_orig = src_idx[i];
                let end_orig = src_idx[i + pat.len() - 1] + 1;
                if start_orig >= emitted {
                    for &c in &orig[emitted..start_orig] {
                        out.push(c);
                    }
                    out.push_str(replacement);
                    emitted = end_orig;
                    i += pat.len();
                    continue;
                }
            }
        }
        i += 1;
    }
    for &c in &orig[emitted..] {
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn redacts_user_paths_identifiers_and_ipv4() {
        let ctx = RedactionContext::new(["AliceSmith"], ["WORKSTATION-09"]);
        let raw = "log=C:\\Users\\AliceSmith\\AppData\\Local\\CMP.log\n\
                   alt=D:/Users/Bob/report.txt\n\
                   pub=C:\\Users\\Public\\Documents\\info.txt\n\
                   host=workstation-09 user=alicesmith\n\
                   endpoint=192.168.10.25:8080\n";
        let red = redact_text(raw, &ctx);
        assert!(red.contains(r"C:\Users\<REDACTED>\AppData\Local\CMP.log"));
        assert!(red.contains("D:/Users/<REDACTED>/report.txt"));
        assert!(red.contains(r"C:\Users\Public\Documents\info.txt"));
        assert!(red.contains("host=<HOST> user=<USER>"));
        assert!(red.contains("endpoint=<IP>:8080"));
        assert!(!red.contains("AliceSmith"));
        assert!(!red.contains("192.168.10.25"));
    }

    #[test]
    fn exempts_pure_ascii_version_fields_only() {
        let ctx = RedactionContext::new(["Alice"], ["MY-PC"]);
        let text = "driver_version: 31.0.15.186\n\
                    os_version=10.0.226.100\n\
                    vbios_version: 90.06.45.00\n\
                    driver_version: 31.0.15.186 from 10.0.0.5\n\
                    remote_ip: 10.0.0.5\n";
        let red = redact_text(text, &ctx);
        assert!(red.contains("driver_version: 31.0.15.186\n"));
        assert!(red.contains("os_version=10.0.226.100\n"));
        assert!(red.contains("vbios_version: 90.06.45.00\n"));
        assert!(red.contains("driver_version: <IP> from <IP>\n"));
        assert!(red.contains("remote_ip: <IP>\n"));

        let mut val = json!({
            "driver_version": "31.0.15.5186",
            "os_version": "10.0.226.100",
            "vbios_version": "90.06.45.00",
            "note": "user Alice on MY-PC at 172.16.0.9 path C:\\Users\\Alice\\x.txt",
            "driver_version_note": "10.0.0.1"
        });
        redact_json_value(&mut val, &ctx);
        assert_eq!(val["driver_version"], "31.0.15.5186");
        assert_eq!(val["os_version"], "10.0.226.100");
        assert_eq!(val["vbios_version"], "90.06.45.00");
        assert_eq!(val["driver_version_note"], "<IP>");
        assert_eq!(
            val["note"],
            "user <USER> on <HOST> at <IP> path C:\\Users\\<REDACTED>\\x.txt"
        );
    }

    #[test]
    fn preserves_non_ip_numbers_and_word_boundaries() {
        let ctx = RedactionContext::new(["win", "Alice"], ["box"]);
        let raw = "version=1.2.3.4.5 invalid=999.1.2.3 format=windows sandbox=1";
        let red = redact_text(raw, &ctx);
        assert_eq!(red, raw);

        // Unicode expansion (e.g. 'İ') before identifier must never drift or panic.
        let uni = "İSTANBUL Đặng Alice 10.1.2.3";
        assert_eq!(redact_text(uni, &ctx), "İSTANBUL Đặng <USER> <IP>");
    }
}
