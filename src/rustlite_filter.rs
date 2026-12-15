// SPDX-License-Identifier: MPL-2.0
// Opt-in local third-party advertising-domain filter. Not a malware scanner.
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

static ENABLED: AtomicBool = AtomicBool::new(false);
static BLOCKED: AtomicUsize = AtomicUsize::new(0);

const DOMAINS: &[&str] = &[
    "doubleclick.net",
    "googlesyndication.com",
    "googleadservices.com",
    "adservice.google.com",
    "ads.yahoo.com",
    "an.yandex.ru",
    "adfox.ru",
    "adsrvr.org",
    "adnxs.com",
    "criteo.com",
    "criteo.net",
    "pubmatic.com",
    "rubiconproject.com",
    "openx.net",
    "smartadserver.com",
    "casalemedia.com",
    "yieldmo.com",
];

pub(crate) fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub(crate) fn set_enabled(value: bool) {
    ENABLED.store(value, Ordering::Relaxed);
}

pub(crate) fn blocked_count() -> usize {
    BLOCKED.load(Ordering::Relaxed)
}

pub(crate) fn record_block() {
    BLOCKED.fetch_add(1, Ordering::Relaxed);
}

fn matches_domain(host: &str, domain: &str) -> bool {
    let host = host.trim_end_matches('.');
    host.eq_ignore_ascii_case(domain)
        || host.get(host.len().saturating_sub(domain.len())..)
            .is_some_and(|tail| tail.eq_ignore_ascii_case(domain))
            && host.as_bytes().get(host.len().saturating_sub(domain.len() + 1)) == Some(&b'.')
}

pub(crate) fn should_block(host: &str, referrer_host: Option<&str>, main_frame: bool) -> bool {
    if main_frame { return false; }
    let Some(referrer) = referrer_host else { return false; };
    DOMAINS.iter().any(|domain| matches_domain(host, domain) && !matches_domain(referrer, domain))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn third_party_ad_hosts() {
        assert!(should_block("ads.doubleclick.net", Some("example.org"), false));
        assert!(should_block("DOUBLECLICK.NET.", Some("example.org"), false));
        assert!(should_block("an.yandex.ru", Some("example.org"), false));
        assert!(should_block("ib.adnxs.com", Some("example.org"), false));
        assert!(should_block("ads.pubmatic.com", Some("example.org"), false));
        assert!(!should_block("yandex.ru", Some("example.org"), false));
    }
    #[test]
    fn preserves_main_pages_and_same_domain() {
        assert!(!should_block("doubleclick.net", Some("example.org"), true));
        assert!(!should_block("ads.doubleclick.net", Some("doubleclick.net"), false));
        assert!(!should_block("ads.doubleclick.net", None, false));
    }
    #[test]
    fn no_partial_suffix_matches() {
        assert!(!should_block("notdoubleclick.net", Some("example.org"), false));
        assert!(!should_block("doubleclick.net.example.org", Some("example.org"), false));
        assert!(!should_block("example.org", Some("example.net"), false));
    }
}
