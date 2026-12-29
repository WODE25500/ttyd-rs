use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ttyd_rs::rate_limit::{
    AuthenticationAttempt, RateKey, RateLimitClock, RateLimitPolicy, RateLimiter,
};

struct ManualClock {
    now: Mutex<Instant>,
}

impl ManualClock {
    fn new() -> Self {
        Self {
            now: Mutex::new(Instant::now()),
        }
    }

    fn advance(&self, duration: Duration) {
        let mut now = self.now.lock().expect("manual clock lock");
        *now += duration;
    }
}

impl RateLimitClock for ManualClock {
    fn now(&self) -> Instant {
        *self.now.lock().expect("manual clock lock")
    }
}

fn policy(max_failures: usize, window: Duration, max_entries: usize) -> RateLimitPolicy {
    RateLimitPolicy {
        enabled: true,
        max_failures,
        window,
        max_entries,
    }
}

#[test]
fn blocks_after_the_failure_limit_and_returns_the_remaining_retry_after() {
    let clock = Arc::new(ManualClock::new());
    let limiter = RateLimiter::with_clock(policy(2, Duration::from_secs(60), 16), clock.clone());
    let key = RateKey::from_ip("192.0.2.10".parse().expect("IPv4"));

    assert!(matches!(
        limiter.evaluate(key, || Some(())),
        AuthenticationAttempt::Authenticated(())
    ));
    assert!(matches!(
        limiter.evaluate(key, || None::<()>),
        AuthenticationAttempt::Rejected
    ));
    assert!(matches!(
        limiter.evaluate(key, || None::<()>),
        AuthenticationAttempt::Rejected
    ));
    assert_eq!(
        limiter.evaluate(key, || Some(())),
        AuthenticationAttempt::Throttled(Duration::from_secs(60))
    );

    clock.advance(Duration::from_secs(59));
    assert_eq!(
        limiter.evaluate(key, || Some(())),
        AuthenticationAttempt::Throttled(Duration::from_secs(1))
    );
    clock.advance(Duration::from_secs(1));
    assert!(matches!(
        limiter.evaluate(key, || Some(())),
        AuthenticationAttempt::Authenticated(())
    ));
}

#[test]
fn successful_auth_resets_the_failure_counter() {
    let limiter = RateLimiter::new(policy(2, Duration::from_secs(60), 16));
    let key = RateKey::from_ip("192.0.2.11".parse().expect("IPv4"));

    assert!(matches!(
        limiter.evaluate(key, || None::<()>),
        AuthenticationAttempt::Rejected
    ));
    assert!(matches!(
        limiter.evaluate(key, || Some("user")),
        AuthenticationAttempt::Authenticated("user")
    ));
    assert!(matches!(
        limiter.evaluate(key, || None::<()>),
        AuthenticationAttempt::Rejected
    ));
    assert!(matches!(
        limiter.evaluate(key, || Some("user")),
        AuthenticationAttempt::Authenticated("user")
    ));
}

#[test]
fn normalized_source_keys_cover_ipv4_ipv6_prefixes_and_mapped_addresses() {
    let mapped = RateKey::from_ip("::ffff:192.0.2.1".parse().expect("mapped IPv4"));
    let plain = RateKey::from_ip("192.0.2.1".parse().expect("IPv4"));
    assert_eq!(mapped, plain);

    let first = RateKey::from_ip("2001:db8:abcd:12::1".parse().expect("IPv6"));
    let same_subnet = RateKey::from_ip("2001:db8:abcd:12:ffff::2".parse().expect("IPv6"));
    let other_subnet = RateKey::from_ip("2001:db8:abcd:13::1".parse().expect("IPv6"));
    assert_eq!(first, same_subnet);
    assert_ne!(first, other_subnet);
}

#[test]
fn entry_table_is_bounded_and_expired_entries_are_cleaned_before_admission() {
    let clock = Arc::new(ManualClock::new());
    let limiter = RateLimiter::with_clock(policy(1, Duration::from_secs(30), 2), clock.clone());
    let keys = [
        RateKey::from_ip("192.0.2.1".parse().expect("IPv4")),
        RateKey::from_ip("192.0.2.2".parse().expect("IPv4")),
        RateKey::from_ip("192.0.2.3".parse().expect("IPv4")),
    ];

    for key in &keys[..2] {
        assert!(matches!(
            limiter.evaluate(*key, || None::<()>),
            AuthenticationAttempt::Rejected
        ));
    }
    assert_eq!(limiter.tracked_entries(), 2);
    assert_eq!(
        limiter.evaluate(keys[2], || Some(())),
        AuthenticationAttempt::Throttled(Duration::from_secs(30))
    );

    clock.advance(Duration::from_secs(30));
    assert!(matches!(
        limiter.evaluate(keys[2], || Some(())),
        AuthenticationAttempt::Authenticated(())
    ));
    assert!(limiter.tracked_entries() <= 2);
}
