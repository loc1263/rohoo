// RequestEvent: descripción de cada request HTTP terminada, para métricas (ver ClientBuilder::request_hook).
// Autor: Luis Oyanader C + Claude
// Fecha: 2026-12-17

use std::time::Duration;

use url::Url;

use crate::error::Error;

/// Una request HTTP ya terminada.
#[derive(Debug)]
pub struct RequestEvent<'a> {
    /// Método HTTP ("GET", "POST").
    pub method: &'a str,
    /// "chart", "quoteSummary", "fundamentals", "quote", "screener",
    /// "getcrumb", "consent" u "other".
    pub endpoint: &'static str,
    /// Ticker de la request si la URL lo trae (en "quote", la lista separada
    /// por comas; en "screener" predefinido, su id).
    pub symbol: String,
    /// URL pedida, sin el crumb.
    pub url: String,
    /// Número de intento dentro de la llamada (1 = el primero).
    pub attempt: u32,
    /// Status HTTP, o 0 si no hubo respuesta (error de red).
    pub status_code: u16,
    /// Lo que tardó la request (sin la espera del limiter).
    pub duration: Duration,
    /// Error de la request (`None` si respondió 200).
    pub error: Option<&'a Error>,
}

impl<'a> RequestEvent<'a> {
    pub(crate) fn new(
        method: &'a str,
        raw_url: &str,
        consent_url: &str,
        attempt: u32,
        status_code: u16,
        duration: Duration,
        error: Option<&'a Error>,
    ) -> Self {
        let mut ev = RequestEvent {
            method,
            endpoint: "other",
            symbol: String::new(),
            url: raw_url.to_string(),
            attempt,
            status_code,
            duration,
            error,
        };
        let Ok(mut u) = Url::parse(raw_url) else {
            return ev;
        };
        let pairs: Vec<(String, String)> = u.query_pairs().into_owned().collect();
        if pairs.iter().any(|(k, _)| k == "crumb") {
            let rest: Vec<_> = pairs.iter().filter(|(k, _)| k != "crumb").collect();
            if rest.is_empty() {
                u.set_query(None);
            } else {
                u.query_pairs_mut().clear().extend_pairs(rest);
            }
            ev.url = u.to_string();
        }
        let query = |name: &str| {
            pairs
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.clone())
                .unwrap_or_default()
        };
        if let Ok(c) = Url::parse(consent_url) {
            if c.host_str() == u.host_str()
                && c.port_or_known_default() == u.port_or_known_default()
                && c.path().trim_end_matches('/') == u.path().trim_end_matches('/')
            {
                ev.endpoint = "consent";
                return ev;
            }
        }
        let last = |prefix: &str| {
            let rest = u.path().strip_prefix(prefix).unwrap_or_default();
            percent_encoding::percent_decode_str(rest)
                .decode_utf8_lossy()
                .into_owned()
        };
        let p = u.path();
        if p.starts_with("/v8/finance/chart/") {
            (ev.endpoint, ev.symbol) = ("chart", last("/v8/finance/chart/"));
        } else if p.starts_with("/v10/finance/quoteSummary/") {
            (ev.endpoint, ev.symbol) = ("quoteSummary", last("/v10/finance/quoteSummary/"));
        } else if p.starts_with("/ws/fundamentals-timeseries/v1/finance/timeseries/") {
            (ev.endpoint, ev.symbol) = (
                "fundamentals",
                last("/ws/fundamentals-timeseries/v1/finance/timeseries/"),
            );
        } else if p == "/v7/finance/quote" {
            (ev.endpoint, ev.symbol) = ("quote", query("symbols"));
        } else if p.starts_with("/v1/finance/screener") {
            (ev.endpoint, ev.symbol) = ("screener", query("scrIds"));
        } else if p == "/v1/test/getcrumb" {
            ev.endpoint = "getcrumb";
        }
        ev
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(url: &str) -> RequestEvent<'static> {
        RequestEvent::new("GET", url, "https://fc.yahoo.com", 1, 200, Duration::ZERO, None)
    }

    #[test]
    fn classifies_endpoints_and_strips_crumb() {
        let e = ev("https://query2.finance.yahoo.com/v8/finance/chart/%5EVIX?range=1y&crumb=abc");
        assert_eq!((e.endpoint, e.symbol.as_str()), ("chart", "^VIX"));
        assert_eq!(
            e.url,
            "https://query2.finance.yahoo.com/v8/finance/chart/%5EVIX?range=1y"
        );

        let e = ev("https://q/v10/finance/quoteSummary/AAPL?modules=price&crumb=c");
        assert_eq!((e.endpoint, e.symbol.as_str()), ("quoteSummary", "AAPL"));

        let e = ev("https://q/ws/fundamentals-timeseries/v1/finance/timeseries/AAPL?type=x");
        assert_eq!(e.endpoint, "fundamentals");

        let e = ev("https://q/v7/finance/quote?symbols=A%2CB&crumb=c");
        assert_eq!((e.endpoint, e.symbol.as_str()), ("quote", "A,B"));
        assert_eq!(e.url, "https://q/v7/finance/quote?symbols=A%2CB");

        let e = ev("https://q/v1/finance/screener/predefined/saved?scrIds=day_gainers");
        assert_eq!((e.endpoint, e.symbol.as_str()), ("screener", "day_gainers"));

        assert_eq!(ev("https://q/v1/test/getcrumb").endpoint, "getcrumb");
        assert_eq!(ev("https://fc.yahoo.com/").endpoint, "consent");
        assert_eq!(ev("https://q/otra/cosa").endpoint, "other");
        assert_eq!(ev("no es una url").endpoint, "other");
    }

    #[test]
    fn crumb_only_query_is_dropped() {
        assert_eq!(ev("https://q/x?crumb=1").url, "https://q/x");
    }
}
