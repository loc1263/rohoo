// Errores de la librería, su clasificación (not found, rate limit, no autorizado) y el parseo de Retry-After.
// Autor: Luis Oyanader C + Claude
// Fecha: 2026-12-17

use std::time::Duration;

use chrono::{DateTime, Utc};
#[cfg(any(feature = "chart", feature = "quote", feature = "screener"))]
use serde::Deserialize;
#[cfg(feature = "info")]
use serde_json::Value;

/// Error de un método de red o de cálculo de la librería.
///
/// El texto de los errores no es parte de la API: para clasificarlos usar
/// [`Error::is_not_found`], [`Error::is_rate_limit`], [`Error::is_unauthorized`]
/// y [`Error::status`], que atraviesan los errores envueltos ("agotados N
/// intentos", contexto de sesión, etc.).
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Respuesta HTTP distinta de 200.
    #[error("{0}")]
    Status(StatusError),

    /// Falla de red o de lectura de la respuesta.
    #[error("error de red: {0}")]
    Network(#[from] reqwest::Error),

    /// Yahoo no tiene datos para el símbolo (HTTP 404 o código "Not Found").
    #[error("{message}")]
    NotFound {
        message: String,
        source: Option<Box<Error>>,
    },

    /// Yahoo limitó la tasa de requests (HTTP 429 o "Too Many Requests" en el cuerpo).
    #[error("{message}")]
    RateLimit {
        message: String,
        source: Option<Box<Error>>,
    },

    /// Error informado por Yahoo en el cuerpo, sin clasificación especial.
    #[error("{0}")]
    Api(String),

    /// La respuesta no se pudo interpretar.
    #[error("{0}")]
    Parse(String),

    /// Parámetros inválidos, detectados antes de tocar la red.
    #[error("{0}")]
    InvalidParams(String),

    /// La respuesta del screener no trajo ningún bloque de resultados. Una
    /// consulta válida sin coincidencias no es un error: devuelve `total` 0.
    #[error("{0}")]
    EmptyScreen(String),

    /// El [`Limiter`](crate::Limiter) falló; la llamada no se reintenta.
    #[error("rohoo: limiter: {0}")]
    Limiter(Box<dyn std::error::Error + Send + Sync>),

    /// Se agotaron los intentos de [`RetryPolicy::max_attempts`](crate::RetryPolicy).
    #[error("agotados {attempts} intentos: {source}")]
    Exhausted { attempts: u32, source: Box<Error> },

    /// Se agotó el presupuesto de [`RateLimitPolicy::max_retries`](crate::RateLimitPolicy).
    #[error("rate limit: agotados {retries} reintentos: {source}")]
    RateLimitExhausted { retries: u32, source: Box<Error> },

    /// Un error con contexto adicional (por ejemplo, la falla del bootstrap).
    #[error("{context}: {source}")]
    Context { context: String, source: Box<Error> },
}

/// Respuesta HTTP distinta de 200: trae el status, la URL, el comienzo del
/// cuerpo y el header `Retry-After`.
#[derive(Debug, Clone, PartialEq)]
pub struct StatusError {
    pub status_code: u16,
    pub url: String,
    /// Primeros 300 bytes del cuerpo.
    pub body: String,
    /// Header `Retry-After` (segundos o fecha HTTP); cero si Yahoo no lo mandó.
    pub retry_after: Duration,
}

impl std::fmt::Display for StatusError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "HTTP {} en {}: {}", self.status_code, self.url, self.body)
    }
}

impl std::error::Error for StatusError {}

/// Resultado con [`Error`] como error.
pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub(crate) fn context(context: impl Into<String>, source: Error) -> Self {
        Error::Context {
            context: context.into(),
            source: Box::new(source),
        }
    }

    fn inner(&self) -> Option<&Error> {
        match self {
            Error::NotFound { source, .. } | Error::RateLimit { source, .. } => source.as_deref(),
            Error::Exhausted { source, .. }
            | Error::RateLimitExhausted { source, .. }
            | Error::Context { source, .. } => Some(source),
            _ => None,
        }
    }

    /// El [`StatusError`] de la cadena de errores, si hubo una respuesta HTTP no 200.
    pub fn status(&self) -> Option<&StatusError> {
        match self {
            Error::Status(s) => Some(s),
            other => other.inner()?.status(),
        }
    }

    /// Símbolo o recurso inexistente (HTTP 404 o error "Not Found" de Yahoo).
    pub fn is_not_found(&self) -> bool {
        match self {
            Error::NotFound { .. } => true,
            Error::Status(s) => s.status_code == 404,
            other => other.inner().is_some_and(Error::is_not_found),
        }
    }

    /// Yahoo está limitando la tasa (HTTP 429 o "Too Many Requests").
    pub fn is_rate_limit(&self) -> bool {
        match self {
            Error::RateLimit { .. } => true,
            Error::Status(s) => s.status_code == 429,
            other => other.inner().is_some_and(Error::is_rate_limit),
        }
    }

    /// HTTP 401 que persistió tras renovar el crumb.
    pub fn is_unauthorized(&self) -> bool {
        match self {
            Error::Status(s) => s.status_code == 401,
            other => other.inner().is_some_and(Error::is_unauthorized),
        }
    }
}

/// Interpreta `Retry-After`, que puede venir en segundos o como fecha HTTP.
/// Devuelve cero si falta o no se entiende.
pub(crate) fn parse_retry_after(h: &str, now: DateTime<Utc>) -> Duration {
    let h = h.trim();
    if h.is_empty() {
        return Duration::ZERO;
    }
    if let Ok(secs) = h.parse::<i64>() {
        return Duration::from_secs(secs.max(0) as u64);
    }
    if let Ok(t) = DateTime::parse_from_rfc2822(h) {
        if let Ok(d) = (t.with_timezone(&Utc) - now).to_std() {
            return d;
        }
    }
    Duration::ZERO
}

#[cfg(feature = "info")]
/// Convierte el `{"quoteSummary":{"error":...}}` de Yahoo en un error. Un
/// código "Not Found" o una descripción de "no data" es [`Error::NotFound`];
/// "too many requests", [`Error::RateLimit`].
pub(crate) fn quote_summary_api_error(ticker: &str, api_err: &Value) -> Error {
    let message = format!("rohoo: quoteSummary de {ticker} devolvió error: {api_err}");
    let code = api_err.get("code").and_then(Value::as_str).unwrap_or("");
    let desc = api_err.get("description").and_then(Value::as_str).unwrap_or("");
    let lower = format!("{code} {desc}").to_lowercase();
    if lower.contains("too many") {
        return Error::RateLimit {
            message,
            source: None,
        };
    }
    if code.eq_ignore_ascii_case("Not Found")
        || lower.contains("quote not found")
        || lower.contains("no data found")
    {
        return Error::NotFound {
            message,
            source: None,
        };
    }
    Error::Api(message)
}

#[cfg(feature = "chart")]
/// Convierte un `{"chart":{"error":{...}}}` de Yahoo en un error clasificable.
pub(crate) fn chart_api_error(ticker: &str, code: &str, description: &str) -> Error {
    let msg = format!("{code}: {description}").trim().to_string();
    let lower = format!("{code} {description}").to_lowercase();
    if lower.contains("too many") {
        return Error::RateLimit {
            message: format!("rohoo: chart de {ticker}: {msg}"),
            source: None,
        };
    }
    if code.eq_ignore_ascii_case("Not Found") || lower.contains("no data found") {
        return Error::NotFound {
            message: format!("rohoo: chart de {ticker}: {msg}"),
            source: None,
        };
    }
    Error::Api(format!("rohoo: chart de {ticker} devolvió error: {msg}"))
}

#[cfg(any(feature = "quote", feature = "screener"))]
/// Convierte un `{"finance":{"error":{...}}}` de Yahoo en un error clasificable.
pub(crate) fn finance_api_error(what: &str, code: &str, description: &str) -> Error {
    let msg = format!("{code}: {description}").trim().to_string();
    let lower = msg.to_lowercase();
    if lower.contains("too many") {
        return Error::RateLimit {
            message: format!("rohoo: {what}: {msg}"),
            source: None,
        };
    }
    if code.eq_ignore_ascii_case("Not Found") {
        return Error::NotFound {
            message: format!("rohoo: {what}: {msg}"),
            source: None,
        };
    }
    Error::Api(format!("rohoo: {what} devolvió error: {msg}"))
}

#[cfg(any(feature = "chart", feature = "quote", feature = "screener"))]
/// Une un error de Yahoo ya clasificado con el error HTTP que lo trajo.
pub(crate) fn with_source(api: Error, http: Error) -> Error {
    let message = format!("{api} ({http})");
    match api {
        Error::NotFound { .. } => Error::NotFound {
            message,
            source: Some(Box::new(http)),
        },
        Error::RateLimit { .. } => Error::RateLimit {
            message,
            source: Some(Box::new(http)),
        },
        other => Error::Context {
            context: other.to_string(),
            source: Box::new(http),
        },
    }
}

#[cfg(any(feature = "chart", feature = "quote", feature = "screener"))]
fn null_as_default<'de, D>(d: D) -> std::result::Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Option::<String>::deserialize(d)?.unwrap_or_default())
}

#[cfg(any(feature = "chart", feature = "quote", feature = "screener"))]
/// El objeto `{"code", "description"}` de los errores que informa Yahoo en el cuerpo.
#[derive(Deserialize)]
pub(crate) struct ApiErrorBody {
    #[serde(default, deserialize_with = "null_as_default")]
    pub code: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub description: String,
}

#[cfg(any(feature = "quote", feature = "screener"))]
#[derive(Deserialize)]
struct FinanceEnvelope {
    finance: Option<FinanceBody>,
}

#[cfg(any(feature = "quote", feature = "screener"))]
#[derive(Deserialize)]
struct FinanceBody {
    error: Option<ApiErrorBody>,
}

#[cfg(any(feature = "quote", feature = "screener"))]
/// El `finance.error` de un cuerpo JSON, si lo trae.
pub(crate) fn finance_error_in(body: &[u8]) -> Option<ApiErrorBody> {
    serde_json::from_slice::<FinanceEnvelope>(body)
        .ok()?
        .finance?
        .error
}

#[cfg(any(feature = "quote", feature = "screener"))]
/// Check de `do_authed_check` para respuestas con `{"finance":{"error":...}}`:
/// detecta un rate limit informado en el cuerpo.
pub(crate) fn finance_rate_limit(what: String) -> impl Fn(&[u8]) -> Option<Error> + Send + Sync {
    move |b| {
        let e = finance_error_in(b)?;
        Some(finance_api_error(&what, &e.code, &e.description))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "info")]
    use serde_json::json;

    fn status(code: u16) -> Error {
        Error::Status(StatusError {
            status_code: code,
            url: "u".into(),
            body: "b".into(),
            retry_after: Duration::ZERO,
        })
    }

    #[test]
    fn status_classification() {
        assert!(status(404).is_not_found());
        assert!(status(429).is_rate_limit());
        assert!(status(401).is_unauthorized());
        assert!(!status(500).is_not_found() && !status(500).is_rate_limit());
    }

    #[test]
    fn classification_crosses_wrappers() {
        let e = Error::Exhausted {
            attempts: 4,
            source: Box::new(status(429)),
        };
        assert!(e.is_rate_limit());
        assert_eq!(e.status().unwrap().status_code, 429);
        let e = Error::context(
            "ctx",
            Error::Exhausted {
                attempts: 2,
                source: Box::new(status(401)),
            },
        );
        assert!(e.is_unauthorized());
        assert!(!e.is_not_found());
    }

    #[test]
    fn retry_after_formats() {
        let now = DateTime::parse_from_rfc3339("2026-01-01T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(parse_retry_after("", now), Duration::ZERO);
        assert_eq!(parse_retry_after(" 120 ", now), Duration::from_secs(120));
        assert_eq!(parse_retry_after("-5", now), Duration::ZERO);
        assert_eq!(parse_retry_after("basura", now), Duration::ZERO);
        assert_eq!(
            parse_retry_after("Thu, 01 Jan 2026 00:00:30 GMT", now),
            Duration::from_secs(30)
        );
        assert_eq!(
            parse_retry_after("Wed, 31 Dec 2025 23:59:00 GMT", now),
            Duration::ZERO
        );
    }

    #[cfg(feature = "info")]
    #[test]
    fn quote_summary_errors() {
        let nf = quote_summary_api_error(
            "X",
            &json!({"code": "Not Found", "description": "Quote not found"}),
        );
        assert!(nf.is_not_found());
        let rl = quote_summary_api_error("X", &json!({"code": "Too Many Requests", "description": ""}));
        assert!(rl.is_rate_limit());
        let other = quote_summary_api_error("X", &json!({"code": "boom"}));
        assert!(!other.is_not_found() && !other.is_rate_limit());
        assert!(other.to_string().contains("quoteSummary de X"));
    }

    #[cfg(all(feature = "chart", any(feature = "quote", feature = "screener")))]
    #[test]
    fn chart_and_finance_errors() {
        assert!(chart_api_error("X", "Not Found", "No data found, symbol may be delisted").is_not_found());
        assert!(chart_api_error("X", "Too Many Requests", "Rate limited").is_rate_limit());
        assert!(matches!(chart_api_error("X", "other", "d"), Error::Api(_)));
        assert!(finance_api_error("screener", "Not Found", "x").is_not_found());
        assert!(finance_api_error("screener", "x", "too many requests").is_rate_limit());
        assert!(matches!(finance_api_error("screener", "x", "y"), Error::Api(_)));
    }

    #[cfg(feature = "chart")]
    #[test]
    fn with_source_keeps_both_classifications() {
        let e = with_source(chart_api_error("X", "Not Found", "d"), status(404));
        assert!(e.is_not_found());
        assert_eq!(e.status().unwrap().status_code, 404);
    }
}
