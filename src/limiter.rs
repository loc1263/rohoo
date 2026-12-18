// Limiter: control del ritmo de las requests, con un limitador por intervalo listo para usar.
// Autor: Luis Oyanader C + Claude
// Fecha: 2026-12-17

use std::future::Future;
use std::sync::Mutex;
use std::time::Duration;

use futures_util::future::BoxFuture;
use tokio::time::Instant;

/// Error que puede devolver un [`Limiter`].
pub type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// Controla el ritmo de las requests de un [`Client`](crate::Client) (ver
/// `ClientBuilder::limiter`). `wait` se completa cuando se puede hacer la
/// siguiente request; si devuelve error, la llamada termina sin reintentar.
/// Cualquier closure `Fn() -> impl Future<Output = Result<(), BoxError>>` lo cumple.
pub trait Limiter: Send + Sync {
    fn wait(&self) -> BoxFuture<'_, Result<(), BoxError>>;
}

impl<F, Fut> Limiter for F
where
    F: Fn() -> Fut + Send + Sync,
    Fut: Future<Output = Result<(), BoxError>> + Send + 'static,
{
    fn wait(&self) -> BoxFuture<'_, Result<(), BoxError>> {
        Box::pin(self())
    }
}

/// Deja pasar como máximo una request cada `gap`, sin importar cuántas tareas
/// esperen (se atienden en orden de llegada). Un mismo limitador puede
/// compartirse entre clientes.
#[derive(Debug)]
pub struct IntervalLimiter {
    gap: Duration,
    next: Mutex<Option<Instant>>,
}

impl IntervalLimiter {
    /// `IntervalLimiter::new(Duration::from_millis(40))` son unas 25 requests
    /// por segundo. Con `gap` cero no espera nunca.
    pub fn new(gap: Duration) -> Self {
        IntervalLimiter {
            gap,
            next: Mutex::new(None),
        }
    }

    /// Reserva el próximo turno y devuelve cuándo le toca. Un turno ya
    /// reservado no se devuelve si el futuro se cancela.
    fn reserve(&self) -> Instant {
        let now = Instant::now();
        let mut next = self.next.lock().unwrap_or_else(|e| e.into_inner());
        let at = next.map_or(now, |n| n.max(now));
        if !self.gap.is_zero() {
            *next = Some(at + self.gap);
        }
        at
    }
}

impl Limiter for IntervalLimiter {
    fn wait(&self) -> BoxFuture<'_, Result<(), BoxError>> {
        let at = self.reserve();
        Box::pin(async move {
            tokio::time::sleep_until(at).await;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn spaces_requests_by_gap() {
        let l = IntervalLimiter::new(Duration::from_millis(100));
        let t0 = Instant::now();
        for i in 0..4u32 {
            l.wait().await.unwrap();
            assert_eq!(t0.elapsed(), Duration::from_millis(100) * i);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn serves_concurrent_waiters_in_order() {
        let l = std::sync::Arc::new(IntervalLimiter::new(Duration::from_millis(50)));
        let t0 = Instant::now();
        let mut handles = Vec::new();
        for _ in 0..3 {
            let l = l.clone();
            handles.push(tokio::spawn(async move {
                l.wait().await.unwrap();
                t0.elapsed()
            }));
        }
        let mut got = Vec::new();
        for h in handles {
            got.push(h.await.unwrap());
        }
        got.sort();
        assert_eq!(
            got,
            vec![
                Duration::ZERO,
                Duration::from_millis(50),
                Duration::from_millis(100)
            ]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn zero_gap_never_waits() {
        let l = IntervalLimiter::new(Duration::ZERO);
        let t0 = Instant::now();
        for _ in 0..5 {
            l.wait().await.unwrap();
        }
        assert_eq!(t0.elapsed(), Duration::ZERO);
    }

    #[tokio::test]
    async fn closures_are_limiters() {
        let l = || async { Err::<(), BoxError>("no".into()) };
        assert!(Limiter::wait(&l).await.is_err());
    }
}
