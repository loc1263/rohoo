// Política de reintentos (RetryPolicy, RateLimitPolicy) y cálculo de las esperas.
// Autor: Luis Oyanader C + Claude
// Fecha: 2026-12-17

use std::sync::Arc;
use std::time::Duration;

use crate::error::{Error, StatusError};

/// Intentos totales (1 inicial + reintentos) con la política por defecto.
pub const MAX_ATTEMPTS: u32 = 4;

/// Base del backoff exponencial entre reintentos (200 ms, 400 ms, 800 ms...).
pub const RETRY_BASE_DELAY: Duration = Duration::from_millis(200);

/// Callback de [`RetryPolicy::on_retry`]: número de intento que falló (1 = el
/// primero), su error y la espera que se aplicará.
pub type OnRetry = Arc<dyn Fn(u32, &Error, Duration) + Send + Sync>;

pub(crate) fn is_retryable_status(code: u16) -> bool {
    code == 429 || code >= 500
}

/// Cómo reintentan los métodos de red ante errores de red, HTTP 429 y 5xx (un
/// HTTP 401 renueva el crumb y también consume un intento).
///
/// `max_attempts` 0 y `base_delay` cero toman los valores por defecto; los
/// booleanos se toman tal cual, así que para cambiar solo un campo conviene
/// partir de [`RetryPolicy::default`].
#[derive(Clone)]
pub struct RetryPolicy {
    /// Total de intentos (1 = sin reintentos). Por defecto 4.
    pub max_attempts: u32,
    /// Espera antes del primer reintento; se duplica en cada uno. Por defecto 200 ms.
    pub base_delay: Duration,
    /// Tope de cada espera, incluida la de `Retry-After`. Cero = sin tope.
    pub max_delay: Duration,
    /// Suma a la espera una fracción aleatoria de hasta `jitter * espera` (0..1).
    pub jitter: f64,
    /// Reintenta los HTTP 429. Con `false` el 429 se devuelve de inmediato
    /// (`is_rate_limit()`) para que el llamador aplique su propio cooldown.
    pub retry_rate_limit: bool,
    /// Espera al menos lo que indique el header `Retry-After`.
    pub honor_retry_after: bool,
    /// Se llama antes de cada espera.
    pub on_retry: Option<OnRetry>,
    /// Si es `Some`, los rate limits tienen su propio presupuesto y backoff:
    /// no consumen `max_attempts` y se ignoran `retry_rate_limit`,
    /// `base_delay`, `max_delay` y `jitter` para ellos.
    pub rate_limit: Option<RateLimitPolicy>,
}

impl Default for RetryPolicy {
    /// 4 intentos, backoff exponencial desde 200 ms, sin tope ni jitter,
    /// reintentando 429 e ignorando `Retry-After`.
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

/// Backoff ante rate limits: antes del reintento `n` (1 = el primero) espera
/// `min(base_delay·2^(n-1), max_delay) + U(0, jitter)`, y al menos el
/// `Retry-After` de la respuesta si `honor_retry_after` (este no se acota).
#[derive(Debug, Clone, Default)]
pub struct RateLimitPolicy {
    /// Cuántas veces se reintenta un rate limit; 0 = devolverlo de inmediato.
    pub max_retries: u32,
    /// Espera antes del primer reintento; se duplica en cada uno.
    pub base_delay: Duration,
    /// Tope de la parte exponencial; cero = sin tope.
    pub max_delay: Duration,
    /// Espera aleatoria uniforme adicional entre 0 y `jitter`.
    pub jitter: Duration,
    /// Espera al menos el header `Retry-After`.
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
    /// Aplica los valores por defecto a los campos en cero.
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

    /// Espera antes del intento `attempt` (>= 1) dado el error del anterior.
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
