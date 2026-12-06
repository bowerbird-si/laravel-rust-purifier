use crate::Policy;

pub(crate) struct Uri<'a> {
    pub value: &'a str,
    pub external: bool,
    pub web_authority: bool,
    pub path: &'a str,
}

pub(crate) fn validate<'a>(input: &'a str, policy: &Policy) -> Option<Uri<'a>> {
    let value = input.trim_matches(|c: char| c.is_ascii_whitespace());
    // RFC 3986 field delimiters are handled below. Exclude characters browsers
    // ignore or reinterpret, in particular raw backslashes and C0 controls.
    let mut bytes = value.bytes();
    while let Some(c) = bytes.next() {
        if c == b'%' {
            if !bytes.next().is_some_and(|b| b.is_ascii_hexdigit())
                || !bytes.next().is_some_and(|b| b.is_ascii_hexdigit())
            {
                return None;
            }
        } else if !(c.is_ascii_alphanumeric() || b"-._~:/?#[]@!$&'()*+,;=".contains(&c)) {
            return None;
        }
    }
    let (main, fragment) = value
        .split_once('#')
        .map_or((value, None), |(main, fragment)| (main, Some(fragment)));
    let (hier, query) = main
        .split_once('?')
        .map_or((main, None), |(hier, query)| (hier, Some(query)));
    if fragment.is_some_and(|f| f.contains(['#', '[', ']'])) || query.is_some_and(|q| q.contains(['[', ']']))
    {
        return None;
    }
    let (scheme, tail) = match hier.split_once(':') {
        Some((scheme, tail)) if !scheme.contains('/') => {
            if !scheme.starts_with(|c: char| c.is_ascii_alphabetic())
                || !scheme
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"+.-".contains(&b))
            {
                return None;
            }
            let scheme = scheme.to_ascii_lowercase();
            if !policy.schemes.contains(&scheme) {
                return None;
            }
            (Some(scheme), tail)
        }
        _ => (None, hier),
    };
    let web = matches!(scheme.as_deref(), None | Some("http" | "https"));
    if let Some(rest) = tail.strip_prefix("//") {
        let split = rest.find('/').unwrap_or(rest.len());
        let (authority, path) = rest.split_at(split);
        if !valid_authority(authority) || path.contains(['[', ']']) {
            return None;
        }
        Some(Uri {
            value,
            external: true,
            web_authority: web,
            path,
        })
    } else {
        if matches!(scheme.as_deref(), Some("http" | "https" | "ftp")) || tail.contains(['[', ']']) {
            return None;
        }
        Some(Uri {
            value,
            external: scheme.is_some(),
            web_authority: false,
            path: tail,
        })
    }
}

fn valid_authority(authority: &str) -> bool {
    // No credentials or percent escapes in hosts. Numeric ports and brackets
    // are interpreted the same way by the browser and the policy matcher.
    let (host, port) = if let Some(literal) = authority.strip_prefix('[') {
        let Some((host, rest)) = literal.split_once(']') else {
            return false;
        };
        if host.parse::<std::net::Ipv6Addr>().is_err() {
            return false;
        }
        if rest.is_empty() {
            return true;
        }
        let Some(port) = rest.strip_prefix(':') else {
            return false;
        };
        (host, Some(port))
    } else {
        let (host, port) = authority
            .split_once(':')
            .map_or((authority, None), |(host, port)| (host, Some(port)));
        if host.is_empty()
            || !host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
        {
            return false;
        }
        (host, port)
    };
    !host.is_empty()
        && port.is_none_or(|port| {
            !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) && port.parse::<u16>().is_ok()
        })
}

pub(crate) fn iframe<'a>(input: &'a str, policy: &Policy) -> Option<&'a str> {
    let uri = validate(input, policy)?;
    if !uri.web_authority || uri.value.len() > 4096 {
        return None;
    }
    // A configured literal path prefix must not be bypassed by path
    // normalization. Encoded path separators, dots, and double escapes are
    // excluded for frames, even if an endpoint would decode them.
    let lower = uri.path.to_ascii_lowercase();
    if lower.split('/').any(|part| matches!(part, "." | ".."))
        || ["%2e", "%2f", "%5c", "%25"]
            .iter()
            .any(|needle| lower.contains(needle))
    {
        return None;
    }
    policy
        .iframe_pattern
        .as_ref()?
        .find(uri.value)
        .filter(|m| m.start() == 0 && m.end() > 0)?;
    Some(uri.value)
}
