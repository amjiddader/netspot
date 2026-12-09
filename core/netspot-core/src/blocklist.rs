//! Domain blocklist: parses hosts files, plain domain lists and `||domain^` filter rules.

use std::collections::HashSet;
use std::net::IpAddr;
use std::sync::{Arc, RwLock};

#[derive(Clone, Default)]
pub struct Blocklist(Arc<RwLock<HashSet<String>>>);

impl Blocklist {
    pub fn new() -> Self {
        Self::default()
    }

    /// Replaces the list with the domains found in `texts`. Returns the number of domains.
    pub fn replace_from_texts<'a>(&self, texts: impl IntoIterator<Item = &'a str>) -> usize {
        let mut set = HashSet::new();
        for text in texts {
            for line in text.lines() {
                if let Some(domain) = parse_line(line) {
                    set.insert(domain);
                }
            }
        }
        let n = set.len();
        *self.0.write().unwrap() = set;
        n
    }

    pub fn len(&self) -> usize {
        self.0.read().unwrap().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// True when `name` or any parent domain (but not a bare TLD) is listed.
    pub fn is_blocked(&self, name: &str) -> bool {
        let set = self.0.read().unwrap();
        if set.is_empty() {
            return false;
        }
        let name = name.trim_end_matches('.').to_ascii_lowercase();
        let mut rest = name.as_str();
        loop {
            if set.contains(rest) {
                return true;
            }
            match rest.split_once('.') {
                Some((_, parent)) if parent.contains('.') => rest = parent,
                _ => return false,
            }
        }
    }
}

fn valid_domain(d: &str) -> bool {
    d.len() <= 253
        && d.contains('.')
        && !d.starts_with('.')
        && !d.ends_with('.')
        && d.parse::<IpAddr>().is_err()
        && d.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.' || b == b'_')
}

pub fn parse_line(line: &str) -> Option<String> {
    let line = line.trim();
    if line.is_empty() || line.starts_with(['#', '!', '[']) {
        return None;
    }
    let candidate = if let Some(rest) = line.strip_prefix("||") {
        // Only plain network rules `||host^`; anything with options may be page specific.
        let (host, tail) = rest.split_once('^')?;
        if !tail.is_empty() {
            return None;
        }
        host
    } else {
        let mut parts = line.split_whitespace();
        let first = parts.next()?;
        match parts.next() {
            Some(second) if first.parse::<IpAddr>().is_ok() => second,
            Some(_) => return None,
            None => first.trim_start_matches("*."),
        }
    };
    let domain = candidate.to_ascii_lowercase();
    if domain == "localhost" || !valid_domain(&domain) {
        return None;
    }
    Some(domain)
}
