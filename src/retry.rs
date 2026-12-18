// Política de reintentos (RetryPolicy, RateLimitPolicy) y cálculo de las esperas.
// Autor: Luis Oyanader C + Claude
// Fecha: 2026-12-17

use std::sync::Arc;
use std::time::Duration;

use crate::error::{Error, StatusError};

pub const MAX_ATTEMPTS: u32 = 4;

pub const RETRY_BASE_DELAY: Duration = Duration::from_millis(200);

pub type OnRetry = Arc<dyn Fn(u32, &Error, Duration) + Send + Sync>;

pub(crate) fn is_retryable_status(code: u16) -> bool {
    code == 429 || code >= 500
}

#[derive(Clone)]
pub struct RetryPolicy {
    pub max_attempts: u32,

    pub base_delay: Duration,

    pub max_delay: Duration,

    pub jitter: f64,

    pub retry_rate_limit: bool,

    pub honor_retry_after: bool,

    pub on_retry: Option<OnRetry>,

    pub rate_limit: Option<RateLimitPolicy>,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        RetryPolicy {
            max_attempts: MAX_ATTEMPTS,
            base_delay: RETRY_BASE_DELAY,
            max_delay: Duration::ZERO,
            jitter: 0.0,
            retry_rate_limit: true,
            honor_retry_after: false,
            on_retry: None,
            rate_limit: None,
        }
    }
}

impl std::fmt::Debug for RetryPolicy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RetryPolicy")
            .field("max_attempts", &self.max_attempts)
            .field("base_delay", &self.base_delay)
            .field("max_delay", &self.max_delay)
            .field("jitter", &self.jitter)
            .field("retry_rate_limit", &self.retry_rate_limit)
            .field("honor_retry_after", &self.honor_retry_after)
            .field("on_retry", &self.on_retry.as_ref().map(|_| "<fn>"))
            .field("rate_limit", &self.rate_limit)
            .finish()
    }
}

#[derive(Debug, Clone, Default)]
pub struct RateLimitPolicy {
    pub max_retries: u32,

    pub base_delay: Duration,

    pub max_delay: Duration,

    pub jitter: Duration,

    pub honor_retry_after: bool,
}

impl RateLimitPolicy {
    pub(crate) fn delay(&self, retry: u32, last: Option<&StatusError>, rnd: &dyn Fn() -> f64) -> Duration {
        let mut d = self
            .base_delay
            .saturating_mul(1 << (retry.saturating_sub(1)).min(30));
        if !self.max_delay.is_zero() && d > self.max_delay {
            d = self.max_delay;
        }
        if !self.jitter.is_zero() {
            d = d.saturating_add(self.jitter.mul_f64(rnd()));
        }
        if self.honor_retry_after {
            if let Some(s) = last {
                d = d.max(s.retry_after);
            }
        }
        d
    }
}

impl RetryPolicy {
    pub(crate) fn normalized(mut self) -> Self {
        if self.max_attempts == 0 {
            self.max_attempts = MAX_ATTEMPTS;
        }
        if self.base_delay.is_zero() {
            self.base_delay = RETRY_BASE_DELAY;
        }
        self.jitter = self.jitter.clamp(0.0, 1.0);
        self
    }

    pub(crate) fn delay(&self, attempt: u32, last: Option<&StatusError>, rnd: &dyn Fn() -> f64) -> Duration {
        let mut d = self
            .base_delay
            .saturating_mul(1 << (attempt.saturating_sub(1)).min(30));
        if !self.max_delay.is_zero() && d > self.max_delay {
            d = self.max_delay;
        }
        if self.jitter > 0.0 {
            d = d.saturating_add(d.mul_f64(self.jitter * rnd()));
        }
        if self.honor_retry_after {
            if let Some(s) = last {
                d = d.max(s.retry_after);
            }
        }
        if !self.max_delay.is_zero() && d > self.max_delay {
            d = self.max_delay;
        }
        d
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(retry_after: u64) -> StatusError {
        StatusError {
            status_code: 429,
            url: String::new(),
            body: String::new(),
            retry_after: Duration::from_secs(retry_after),
        }
    }

    #[test]
    fn exponential_backoff() {
        let p = RetryPolicy::default();
        let none = || 0.0;
        assert_eq!(p.delay(1, None, &none), Duration::from_millis(200));
        assert_eq!(p.delay(2, None, &none), Duration::from_millis(400));
        assert_eq!(p.delay(3, None, &none), Duration::from_millis(800));
    }

    #[test]
    fn max_delay_caps_everything_including_retry_after() {
        let p = RetryPolicy {
            max_delay: Duration::from_secs(1),
            honor_retry_after: true,
            ..Default::default()
        };
        let none = || 0.0;
        assert_eq!(p.delay(10, None, &none), Duration::from_secs(1));
        assert_eq!(p.delay(1, Some(&st(60)), &none), Duration::from_secs(1));
    }

    #[test]
    fn retry_after_raises_the_delay_when_honored() {
        let none = || 0.0;
        let p = RetryPolicy {
            honor_retry_after: true,
            ..Default::default()
        };
        assert_eq!(p.delay(1, Some(&st(5)), &none), Duration::from_secs(5));
        let p = RetryPolicy::default();
        assert_eq!(p.delay(1, Some(&st(5)), &none), Duration::from_millis(200));
    }

    #[test]
    fn jitter_adds_a_fraction() {
        let p = RetryPolicy {
            jitter: 0.5,
            ..Default::default()
        };
        assert_eq!(p.delay(1, None, &|| 1.0), Duration::from_millis(300));
        assert_eq!(p.delay(1, None, &|| 0.0), Duration::from_millis(200));
    }

    #[test]
    fn huge_attempt_does_not_overflow() {
        let p = RetryPolicy::default();
        let d = p.delay(500, None, &|| 0.0);
        assert!(d >= Duration::from_secs(200));
    }

    #[test]
    fn normalized_fills_zero_fields() {
        let p = RetryPolicy {
            max_attempts: 0,
            base_delay: Duration::ZERO,
            jitter: 7.0,
            ..Default::default()
        }
        .normalized();
        assert_eq!(p.max_attempts, MAX_ATTEMPTS);
        assert_eq!(p.base_delay, RETRY_BASE_DELAY);
        assert_eq!(p.jitter, 1.0);
    }

    #[test]
    fn rate_limit_policy_delay() {
        let rl = RateLimitPolicy {
            max_retries: 5,
            base_delay: Duration::from_secs(1),
            max_delay: Duration::from_secs(4),
            jitter: Duration::from_millis(100),
            honor_retry_after: true,
        };
        assert_eq!(rl.delay(1, None, &|| 0.0), Duration::from_secs(1));
        assert_eq!(rl.delay(3, None, &|| 0.0), Duration::from_secs(4));
        assert_eq!(rl.delay(5, None, &|| 0.5), Duration::from_millis(4050));
        assert_eq!(rl.delay(1, Some(&st(30)), &|| 0.0), Duration::from_secs(30));
    }
}
