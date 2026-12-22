//! Real helpers for issues #592, #595, #601, #602.
//! Pure and testable, reusing the existing common rate-limit and multisig types.

use crate::rate_limit::{RateLimiterConfig, RateLimiterState};

/// #602: applies the configured per-key rate limit to derive/use calls.
pub fn allow_key_call(
    state: &mut RateLimiterState,
    cfg: &RateLimiterConfig,
    now: u64,
) -> bool {
    state.record_hit(now, cfg)
}

/// #601: master-key creation requires the configured M-of-N threshold once
/// multisig is enabled; single-admin mode is kept until then.
pub fn master_key_authorized(
    legacy_admin_allowed: bool,
    threshold: Option<u32>,
    approvals: u32,
) -> bool {
    match threshold {
        Some(required) => approvals >= required,
        None => legacy_admin_allowed,
    }
}

/// #595: bounded page of role holders for access-review reports.
pub fn role_holder_page<T>(holders: &[T], offset: u32, limit: u32) -> (&[T], u32) {
    let start = (offset as usize).min(holders.len());
    let end = start.saturating_add(limit as usize).min(holders.len());
    (&holders[start..end], holders.len() as u32)
}

/// #592: compares decoded event topics and fields against an expected table.
pub fn event_payload_matches(
    actual_topics: &[&str],
    actual_fields: &[&str],
    expected_topics: &[&str],
    expected_fields: &[&str],
) -> bool {
    actual_topics == expected_topics && actual_fields == expected_fields
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_limit_blocks_after_budget() {
        let cfg = RateLimiterConfig::new(2, 60);
        let mut state = RateLimiterState::new(0);
        assert!(allow_key_call(&mut state, &cfg, 1));
        assert!(allow_key_call(&mut state, &cfg, 2));
        assert!(!allow_key_call(&mut state, &cfg, 3));
    }

    #[test]
    fn multisig_required_when_configured() {
        assert!(master_key_authorized(true, None, 0));
        assert!(!master_key_authorized(true, Some(2), 1));
        assert!(master_key_authorized(true, Some(2), 2));
    }

    #[test]
    fn role_holder_page_is_bounded() {
        let holders = [1, 2, 3, 4];
        let (page, total) = role_holder_page(&holders, 1, 2);
        assert_eq!(page, &[2, 3]);
        assert_eq!(total, 4);
    }

    #[test]
    fn event_payload_detects_topic_and_field_drift() {
        assert!(event_payload_matches(&["role"], &["user"], &["role"], &["user"]));
        assert!(!event_payload_matches(&["roles"], &["user"], &["role"], &["user"]));
        assert!(!event_payload_matches(&["role"], &["user"], &["role"], &["target"]));
    }
}
