// Transporte HTTP: requests, reintentos con backoff y renovación del crumb ante un 401.
// Autor: Luis Oyanader C + Claude
// Fecha: 2026-12-17

use std::time::{Duration, Instant};

use chrono::Utc;
use reqwest::header::{ACCEPT, CONTENT_TYPE, RETRY_AFTER, USER_AGENT};
use reqwest::Method;

use crate::client::Client;
use crate::error::{parse_retry_after, Error, Result, StatusError};
use crate::hooks::RequestEvent;
use crate::retry::is_retryable_status;

/// Inspecciona un cuerpo con status 200: si devuelve un error de rate limit
/// (p. ej. un `chart.error` "Too Many Requests") se trata como un 429.
pub(crate) type BodyCheck<'a> = &'a (dyn Fn(&[u8]) -> Option<Error> + Send + Sync);

impl Client {
    pub(crate) async fn do_get(&self, url: &str) -> Result<Vec<u8>> {
        self.do_attempt(&Method::GET, url, None, 1).await
    }

    /// Una request con el User-Agent del cliente: espera al limiter, si hay, y
    /// avisa al hook de requests después. `body`, si existe, se manda como JSON.
    async fn do_attempt(
        &self,
        method: &Method,
        url: &str,
        body: Option<&[u8]>,
        attempt: u32,
    ) -> Result<Vec<u8>> {
        let cfg = self.cfg();
        if let Some(l) = &cfg.limiter {
            l.wait().await.map_err(Error::Limiter)?;
        }
        let start = Instant::now();
        let (status, result) = self.round_trip(method, url, body).await;
        if let Some(hook) = &cfg.request_hook {
            hook(&RequestEvent::new(
                method.as_str(),
                url,
                &cfg.consent_url,
                attempt,
                status,
                start.elapsed(),
                result.as_ref().err(),
            ));
        }
        result
    }

    /// Hace la request y devuelve el status (0 si no hubo respuesta) y el
    /// cuerpo, o un [`Error::Status`] si el status no es 200.
    async fn round_trip(&self, method: &Method, url: &str, body: Option<&[u8]>) -> (u16, Result<Vec<u8>>) {
        let mut req = self
            .http()
            .request(method.clone(), url)
            .header(USER_AGENT, &self.cfg().user_agent)
            .header(ACCEPT, "*/*");
        if let Some(b) = body {
            req = req.header(CONTENT_TYPE, "application/json").body(b.to_vec());
        }
        let resp = match req.send().await {
            Ok(r) => r,
            Err(e) => return (0, Err(e.into())),
        };
        let status = resp.status().as_u16();
        let retry_after = resp
            .headers()
            .get(RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .map_or(Duration::ZERO, |h| parse_retry_after(h, Utc::now()));
        let bytes = match resp.bytes().await {
            Ok(b) => b,
            Err(e) => return (status, Err(e.into())),
        };
        if status != 200 {
            let head = &bytes[..bytes.len().min(300)];
            let err = StatusError {
                status_code: status,
                url: url.to_string(),
                body: String::from_utf8_lossy(head).into_owned(),
                retry_after,
            };
            return (status, Err(Error::Status(err)));
        }
        (status, Ok(bytes.to_vec()))
    }

    async fn sleep(&self, d: Duration) {
        match &self.cfg().sleeper {
            Some(s) => s(d).await,
            None => tokio::time::sleep(d).await,
        }
    }

    #[cfg(feature = "timeseries")]
    /// GET con reintentos y renovación del crumb (ver [`do_authed_check`](Self::do_authed_check)).
    pub(crate) async fn do_get_authed(
        &self,
        build_url: &(dyn Fn() -> String + Send + Sync),
    ) -> Result<Vec<u8>> {
        self.do_authed_check(&Method::GET, build_url, None, None).await
    }

    /// Única implementación de los reintentos y la renovación del crumb.
    ///
    /// Errores de red, HTTP 429 y 5xx se reintentan con backoff exponencial; un
    /// HTTP 401 dispara un `bootstrap` (cookies y crumb nuevos) y se reintenta
    /// con la URL reconstruida, porque la mayoría de las URL llevan el crumb
    /// vigente. Con `RetryPolicy::rate_limit`, los 429 tienen su propio
    /// presupuesto y backoff y no consumen `max_attempts`.
    pub(crate) async fn do_authed_check(
        &self,
        method: &Method,
        build_url: &(dyn Fn() -> String + Send + Sync),
        body: Option<&[u8]>,
        check: Option<BodyCheck<'_>>,
    ) -> Result<Vec<u8>> {
        let policy = self.retry_policy();
        let rl = policy.rate_limit.as_ref();
        let rnd = || rand::random::<f64>();
        let mut last_err: Option<Error> = None;
        let mut wait = Duration::ZERO;
        // Intentos que cuentan para max_attempts, y reintentos por rate limit.
        let (mut attempts, mut rl_retries) = (0u32, 0u32);

        for done in 0u32.. {
            if done > 0 {
                if let (Some(cb), Some(e)) = (&policy.on_retry, &last_err) {
                    cb(done, e, wait);
                }
                self.sleep(wait).await;
            }
            let err = match self.do_attempt(method, &build_url(), body, done + 1).await {
                Ok(b) => match (check, rl) {
                    (Some(chk), Some(_)) => match chk(&b) {
                        Some(e) if e.is_rate_limit() => e,
                        _ => return Ok(b),
                    },
                    _ => return Ok(b),
                },
                Err(e) => e,
            };
            if matches!(err, Error::Limiter(_)) {
                return Err(err);
            }

            let status = err.status().cloned();
            if let Some(rl) = rl {
                if err.is_rate_limit() {
                    if rl_retries >= rl.max_retries {
                        return Err(Error::RateLimitExhausted {
                            retries: rl_retries,
                            source: Box::new(err),
                        });
                    }
                    rl_retries += 1;
                    wait = rl.delay(rl_retries, status.as_ref(), &rnd);
                    last_err = Some(err);
                    continue;
                }
            }
            if let Some(st) = &status {
                match st.status_code {
                    401 => {
                        if let Err(e) = self.bootstrap().await {
                            return Err(Error::context("rohoo: re-autenticación tras HTTP 401 falló", e));
                        }
                    }
                    429 if !policy.retry_rate_limit => return Err(err),
                    code if !is_retryable_status(code) && code != 401 => return Err(err),
                    _ => {}
                }
            }
            // Sin status: error de red (timeout, conexión reiniciada, DNS...), reintentable.
            attempts += 1;
            if attempts >= policy.max_attempts {
                last_err = Some(err);
                break;
            }
            wait = policy.delay(attempts, status.as_ref(), &rnd);
            last_err = Some(err);
        }
        let source = last_err.expect("el bucle solo termina tras un error");
        Err(Error::Exhausted {
            attempts: policy.max_attempts,
            source: Box::new(source),
        })
    }
}
