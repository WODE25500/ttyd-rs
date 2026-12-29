use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RateLimitPolicy {
    pub enabled: bool,
    pub max_failures: usize,
    pub window: Duration,
    pub max_entries: usize,
}

impl Default for RateLimitPolicy {
    fn default() -> Self {
        Self {
            enabled: true,
            max_failures: 10,
            window: Duration::from_secs(60),
            max_entries: 4096,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RateKey {
    V4([u8; 4]),
    V6([u8; 8]),
}

impl RateKey {
    pub fn from_ip(address: IpAddr) -> Self {
        match address.to_canonical() {
            IpAddr::V4(address) => Self::V4(address.octets()),
            IpAddr::V6(address) => {
                let octets = address.octets();
                let mut prefix = [0_u8; 8];
                prefix.copy_from_slice(&octets[..8]);
                Self::V6(prefix)
            }
        }
    }
}

pub trait RateLimitClock: Send + Sync {
    fn now(&self) -> Instant;
}

#[derive(Debug, Default)]
pub struct SystemClock;

impl RateLimitClock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum AuthenticationAttempt<T> {
    Authenticated(T),
    Rejected,
    Throttled(Duration),
}

#[derive(Debug, Clone, Copy)]
struct FailureEntry {
    failures: usize,
    window_started: Instant,
}

#[derive(Debug)]
struct LimiterState {
    entries: HashMap<RateKey, FailureEntry>,
    last_cleanup: Instant,
}

pub struct RateLimiter {
    policy: RateLimitPolicy,
    clock: Arc<dyn RateLimitClock>,
    state: Mutex<LimiterState>,
}

impl RateLimiter {
    pub fn new(policy: RateLimitPolicy) -> Self {
        Self::with_clock(policy, Arc::new(SystemClock))
    }

    pub fn with_clock(policy: RateLimitPolicy, clock: Arc<dyn RateLimitClock>) -> Self {
        let now = clock.now();
        Self {
            policy,
            clock,
            state: Mutex::new(LimiterState {
                entries: HashMap::new(),
                last_cleanup: now,
            }),
        }
    }

    pub fn evaluate<T>(
        &self,
        key: RateKey,
        authenticate: impl FnOnce() -> Option<T>,
    ) -> AuthenticationAttempt<T> {
        if !self.policy.enabled {
            return authenticate().map_or(
                AuthenticationAttempt::Rejected,
                AuthenticationAttempt::Authenticated,
            );
        }

        let now = self.clock.now();
        let mut state = match self.state.lock() {
            Ok(state) => state,
            Err(poisoned) => poisoned.into_inner(),
        };

        if now.saturating_duration_since(state.last_cleanup) >= self.policy.window {
            self.prune_expired(&mut state, now);
            state.last_cleanup = now;
        }

        if let Some(entry) = state.entries.get(&key).copied() {
            let elapsed = now.saturating_duration_since(entry.window_started);
            if elapsed >= self.policy.window {
                state.entries.remove(&key);
            } else if entry.failures >= self.policy.max_failures {
                return AuthenticationAttempt::Throttled(
                    self.policy.window.saturating_sub(elapsed),
                );
            }
        }

        if !state.entries.contains_key(&key) && state.entries.len() >= self.policy.max_entries {
            self.prune_expired(&mut state, now);
            state.last_cleanup = now;
            if state.entries.len() >= self.policy.max_entries {
                return AuthenticationAttempt::Throttled(self.policy.window);
            }
        }

        match authenticate() {
            Some(identity) => {
                state.entries.remove(&key);
                AuthenticationAttempt::Authenticated(identity)
            }
            None => {
                let entry = state.entries.entry(key).or_insert(FailureEntry {
                    failures: 0,
                    window_started: now,
                });
                entry.failures = entry.failures.saturating_add(1);
                AuthenticationAttempt::Rejected
            }
        }
    }

    pub fn tracked_entries(&self) -> usize {
        match self.state.lock() {
            Ok(state) => state.entries.len(),
            Err(poisoned) => poisoned.into_inner().entries.len(),
        }
    }

    fn prune_expired(&self, state: &mut LimiterState, now: Instant) {
        state.entries.retain(|_, entry| {
            now.saturating_duration_since(entry.window_started) < self.policy.window
        });
    }
}
