// Errores de la librería, su clasificación (not found, rate limit, no autorizado) y el parseo de Retry-After.
// Autor: Luis Oyanader C + Claude
// Fecha: 2026-12-17

use std::time::Duration;

use chrono::{DateTime, Utc};

use crate::lang::Lang;
use crate::messages::Msg;
#[cfg(any(feature = "chart", feature = "quote", feature = "screener"))]
use serde::Deserialize;
#[cfg(feature = "info")]
use serde_json::Value;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Status(StatusError),

    #[error("{0}")]
    Network(#[from] reqwest::Error),

    #[error("{message}")]
    NotFound {
        message: String,
        source: Option<Box<Error>>,
    },

    #[error("{message}")]
    RateLimit {
        message: String,
        source: Option<Box<Error>>,
    },

    #[error("{0}")]
    Api(String),

    #[error("{0}")]
    Parse(String),

    #[error("{0}")]
    InvalidParams(String),

    #[error("{0}")]
    EmptyScreen(String),

    #[error("rohoo: limiter: {0}")]
    Limiter(Box<dyn std::error::Error + Send + Sync>),

    #[error("{}: {source}", Msg::Exhausted { attempts: *.attempts }.text(*.lang))]
    Exhausted {
        attempts: u32,
        source: Box<Error>,
        lang: Lang,
    },

    #[error("{}: {source}", Msg::RateLimitExhausted { retries: *.retries }.text(*.lang))]
    RateLimitExhausted {
        retries: u32,
        source: Box<Error>,
        lang: Lang,
    },

    #[error("{context}: {source}")]
    Context { context: String, source: Box<Error> },
}

#[derive(Debug, Clone, PartialEq)]
pub struct StatusError {
    pub status_code: u16,
    pub url: String,

    pub body: String,

    pub retry_after: Duration,
}

impl std::fmt::Display for StatusError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "HTTP {} {}: {}", self.status_code, self.url, self.body)
    }
}

impl std::error::Error for StatusError {}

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

    pub fn status(&self) -> Option<&StatusError> {
        match self {
            Error::Status(s) => Some(s),
            other => other.inner()?.status(),
        }
    }

    pub fn is_not_found(&self) -> bool {
        match self {
            Error::NotFound { .. } => true,
            Error::Status(s) => s.status_code == 404,
            other => other.inner().is_some_and(Error::is_not_found),
        }
    }

    pub fn is_rate_limit(&self) -> bool {
        match self {
            Error::RateLimit { .. } => true,
            Error::Status(s) => s.status_code == 429,
            other => other.inner().is_some_and(Error::is_rate_limit),
        }
    }

    pub fn is_unauthorized(&self) -> bool {
        match self {
            Error::Status(s) => s.status_code == 401,
            other => other.inner().is_some_and(Error::is_unauthorized),
        }
    }
}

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
pub(crate) fn quote_summary_api_error(ticker: &str, api_err: &Value, lang: Lang) -> Error {
    let message = Msg::QuoteSummaryApi {
        ticker,
        detail: &api_err.to_string(),
    }
    .text(lang);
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
pub(crate) fn chart_api_error(ticker: &str, code: &str, description: &str, lang: Lang) -> Error {
    let msg = format!("{code}: {description}").trim().to_string();
    let lower = format!("{code} {description}").to_lowercase();
    let tagged = || Msg::ChartError { ticker, msg: &msg }.text(lang);
    if lower.contains("too many") {
        return Error::RateLimit {
            message: tagged(),
            source: None,
        };
    }
    if code.eq_ignore_ascii_case("Not Found") || lower.contains("no data found") {
        return Error::NotFound {
            message: tagged(),
            source: None,
        };
    }
    Error::Api(Msg::ChartApi { ticker, msg: &msg }.text(lang))
}

#[cfg(any(feature = "quote", feature = "screener"))]
pub(crate) fn finance_api_error(what: &str, code: &str, description: &str, lang: Lang) -> Error {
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
    Error::Api(Msg::FinanceApi { what, msg: &msg }.text(lang))
}

#[cfg(any(feature = "chart", feature = "quote", feature = "screener"))]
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
pub(crate) fn finance_error_in(body: &[u8]) -> Option<ApiErrorBody> {
    serde_json::from_slice::<FinanceEnvelope>(body)
        .ok()?
        .finance?
        .error
}

#[cfg(any(feature = "quote", feature = "screener"))]
pub(crate) fn finance_rate_limit(what: String, lang: Lang) -> impl Fn(&[u8]) -> Option<Error> + Send + Sync {
    move |b| {
        let e = finance_error_in(b)?;
        Some(finance_api_error(&what, &e.code, &e.description, lang))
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
            lang: Lang::En,
        };
        assert!(e.is_rate_limit());
        assert_eq!(e.status().unwrap().status_code, 429);
        let e = Error::context(
            "ctx",
            Error::Exhausted {
                attempts: 2,
                source: Box::new(status(401)),
                lang: Lang::En,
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
            Lang::En,
        );
        assert!(nf.is_not_found());
        let rl = quote_summary_api_error(
            "X",
            &json!({"code": "Too Many Requests", "description": ""}),
            Lang::En,
        );
        assert!(rl.is_rate_limit());
        let other = quote_summary_api_error("X", &json!({"code": "boom"}), Lang::En);
        assert!(!other.is_not_found() && !other.is_rate_limit());
        assert!(other.to_string().contains("quoteSummary for X"));
    }

    #[cfg(all(feature = "chart", any(feature = "quote", feature = "screener")))]
    #[test]
    fn chart_and_finance_errors() {
        assert!(chart_api_error(
            "X",
            "Not Found",
            "No data found, symbol may be delisted",
            Lang::En
        )
        .is_not_found());
        assert!(chart_api_error("X", "Too Many Requests", "Rate limited", Lang::En).is_rate_limit());
        assert!(matches!(
            chart_api_error("X", "other", "d", Lang::En),
            Error::Api(_)
        ));
        assert!(finance_api_error("screener", "Not Found", "x", Lang::En).is_not_found());
        assert!(finance_api_error("screener", "x", "too many requests", Lang::En).is_rate_limit());
        assert!(matches!(
            finance_api_error("screener", "x", "y", Lang::En),
            Error::Api(_)
        ));
    }

    #[cfg(feature = "chart")]
    #[test]
    fn with_source_keeps_both_classifications() {
        let e = with_source(chart_api_error("X", "Not Found", "d", Lang::En), status(404));
        assert!(e.is_not_found());
        assert_eq!(e.status().unwrap().status_code, 404);
    }
}
