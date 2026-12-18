// Cotizaciones actuales (endpoint v7/finance/quote): Quote, quotes y shares_outstanding.
// Autor: Luis Oyanader C + Claude
// Fecha: 2026-12-17

use std::collections::HashSet;

use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::client::Client;
use crate::error::{
    finance_api_error, finance_error_in, finance_rate_limit, with_source, ApiErrorBody, Error, Result,
};
use crate::json::{as_f64, as_i64, raw_value};

/// Cuántos símbolos pide [`Client::quotes`] en cada request a Yahoo.
pub const QUOTE_BATCH_SIZE: usize = 100;

/// Cotización de un símbolo según `/v7/finance/quote`. Los campos tipados son
/// los más usados (cero si Yahoo no los manda); `raw` trae todos los campos tal cual.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Quote {
    pub symbol: String,
    pub short_name: String,
    pub long_name: String,
    /// "EQUITY", "ETF", "CURRENCY", "INDEX", "CRYPTOCURRENCY"...
    pub quote_type: String,
    pub exchange: String,
    pub full_exchange_name: String,
    /// Moneda de `price` y `market_cap`.
    pub currency: String,
    /// "REGULAR", "PRE", "POST", "CLOSED"...
    pub market_state: String,

    /// regularMarketPrice
    pub price: f64,
    /// regularMarketPreviousClose
    pub previous_close: f64,
    /// regularMarketChange
    pub change: f64,
    /// regularMarketChangePercent, en porcentaje
    pub change_percent: f64,
    /// regularMarketOpen
    pub open: f64,
    /// regularMarketDayHigh
    pub day_high: f64,
    /// regularMarketDayLow
    pub day_low: f64,
    /// regularMarketVolume
    pub volume: f64,
    /// En `currency`; 0 en índices, monedas y la mayoría de los ETF.
    pub market_cap: f64,

    /// regularMarketTime en la zona del exchange (UTC si no se conoce la
    /// zona); `None` si Yahoo no lo manda.
    pub time: Option<DateTime<Tz>>,

    pub raw: Map<String, Value>,
}

#[derive(Deserialize)]
struct QuoteEnvelope {
    #[serde(rename = "quoteResponse")]
    quote_response: QuoteResponse,
}

#[derive(Deserialize)]
struct QuoteResponse {
    result: Option<Vec<Map<String, Value>>>,
    error: Option<ApiErrorBody>,
}

impl Client {
    /// Pide la cotización de varios símbolos con `/v7/finance/quote`, en lotes
    /// de [`QUOTE_BATCH_SIZE`] (un request por lote, en serie). Los símbolos
    /// vacíos y repetidos se descartan; los que Yahoo no conoce no aparecen en
    /// el resultado (no es un error). El orden es el de Yahoo: para buscar por
    /// símbolo, indexar por [`Quote::symbol`].
    ///
    /// Si un lote falla, el error descarta lo obtenido; para conservar las
    /// cotizaciones de los lotes anteriores usar [`quotes_partial`](Self::quotes_partial).
    pub async fn quotes<S: AsRef<str>>(&self, symbols: &[S]) -> Result<Vec<Quote>> {
        match self.quotes_partial(symbols).await {
            (out, None) => Ok(out),
            (_, Some(e)) => Err(e),
        }
    }

    /// Como [`quotes`](Self::quotes), pero si un lote falla devuelve las
    /// cotizaciones de los lotes anteriores junto con el error.
    pub async fn quotes_partial<S: AsRef<str>>(&self, symbols: &[S]) -> (Vec<Quote>, Option<Error>) {
        let syms = unique_symbols(symbols);
        let mut out = Vec::new();
        for batch in syms.chunks(QUOTE_BATCH_SIZE) {
            match self.quote_batch(batch).await {
                Ok(qs) => out.extend(qs),
                Err(e) => return (out, Some(e)),
            }
        }
        (out, None)
    }

    async fn quote_batch(&self, batch: &[String]) -> Result<Vec<Quote>> {
        let what = if batch.len() == 1 {
            format!("quote de {}", batch[0])
        } else {
            "quote".to_string()
        };
        let symbols = batch.join(",");
        let query = [
            ("symbols", symbols.as_str()),
            ("formatted", "false"),
            ("lang", "en-US"),
            ("region", "US"),
        ];
        let check = finance_rate_limit(what.clone());
        let raw = match self
            .authed_request(Method::GET, "/v7/finance/quote", &query, None, Some(&check))
            .await
        {
            Ok(r) => r,
            Err(err) => {
                let api = err
                    .status()
                    .and_then(|s| finance_error_in(s.body.as_bytes()))
                    .map(|e| finance_api_error(&what, &e.code, &e.description));
                return Err(match api {
                    Some(api) => with_source(api, err),
                    None => err,
                });
            }
        };
        let r: QuoteEnvelope = serde_json::from_slice(&raw)
            .map_err(|e| Error::Parse(format!("rohoo: no se pudo parsear la respuesta de {what}: {e}")))?;
        if let Some(e) = r.quote_response.error {
            return Err(finance_api_error(&what, &e.code, &e.description));
        }
        Ok(r.quote_response
            .result
            .unwrap_or_default()
            .into_iter()
            .map(Quote::from_map)
            .collect())
    }
}

fn unique_symbols<S: AsRef<str>>(symbols: &[S]) -> Vec<String> {
    let mut seen = HashSet::new();
    symbols
        .iter()
        .map(|s| s.as_ref().trim())
        .filter(|s| !s.is_empty() && seen.insert(*s))
        .map(String::from)
        .collect()
}

impl Quote {
    /// Arma una cotización desde un objeto de Yahoo, quitando el envoltorio
    /// `{raw, fmt}` de los números.
    pub(crate) fn from_map(mut m: Map<String, Value>) -> Quote {
        for v in m.values_mut() {
            *v = raw_value(v);
        }
        let num = |k: &str| m.get(k).and_then(as_f64).unwrap_or(0.0);
        let text = |k: &str| m.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        let time = m
            .get("regularMarketTime")
            .and_then(as_i64)
            .filter(|t| *t > 0)
            .and_then(|t| {
                let tz = text("exchangeTimezoneName").parse::<Tz>().unwrap_or(Tz::UTC);
                Some(DateTime::<Utc>::from_timestamp(t, 0)?.with_timezone(&tz))
            });
        Quote {
            symbol: text("symbol"),
            short_name: text("shortName"),
            long_name: text("longName"),
            quote_type: text("quoteType"),
            exchange: text("exchange"),
            full_exchange_name: text("fullExchangeName"),
            currency: text("currency"),
            market_state: text("marketState"),
            price: num("regularMarketPrice"),
            previous_close: num("regularMarketPreviousClose"),
            change: num("regularMarketChange"),
            change_percent: num("regularMarketChangePercent"),
            open: num("regularMarketOpen"),
            day_high: num("regularMarketDayHigh"),
            day_low: num("regularMarketDayLow"),
            volume: num("regularMarketVolume"),
            market_cap: num("marketCap"),
            time,
            raw: m,
        }
    }

    /// [`shares_outstanding`] de `self.raw`: las acciones en circulación, o 0
    /// si Yahoo no las informa.
    pub fn shares(&self) -> f64 {
        shares_outstanding(&self.raw)
    }
}

/// Acciones en circulación de `m`, un mapa de [`Quote::raw`] o el de
/// [`Client::info`]: `sharesOutstanding` y, si no viene o no es positivo,
/// `impliedSharesOutstanding` (la cifra que suma todas las clases de
/// acciones). Acepta los valores planos de `quotes` y los `{"raw": ...}` de
/// quoteSummary. Devuelve 0 si Yahoo no informa ninguno.
pub fn shares_outstanding(m: &Map<String, Value>) -> f64 {
    ["sharesOutstanding", "impliedSharesOutstanding"]
        .iter()
        .filter_map(|k| m.get(*k).map(raw_value).as_ref().and_then(as_f64))
        .find(|v| *v > 0.0)
        .unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn map(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn unique_symbols_trims_and_dedups() {
        assert_eq!(
            unique_symbols(&[" AAPL", "", "MSFT", "AAPL", "  "]),
            vec!["AAPL", "MSFT"]
        );
    }

    #[test]
    fn shares_prefers_outstanding_then_implied() {
        assert_eq!(
            shares_outstanding(&map(
                json!({"sharesOutstanding": 10, "impliedSharesOutstanding": 20})
            )),
            10.0
        );
        assert_eq!(
            shares_outstanding(&map(
                json!({"sharesOutstanding": 0, "impliedSharesOutstanding": 20})
            )),
            20.0
        );
        assert_eq!(
            shares_outstanding(&map(json!({"sharesOutstanding": {"raw": 7, "fmt": "7"}}))),
            7.0
        );
        assert_eq!(shares_outstanding(&map(json!({}))), 0.0);
    }

    #[test]
    fn from_map_builds_typed_fields() {
        let q = Quote::from_map(map(json!({
            "symbol": "7203.T", "currency": "JPY", "regularMarketPrice": {"raw": 3150.5, "fmt": "3,150.5"},
            "regularMarketTime": 1712728800, "exchangeTimezoneName": "Asia/Tokyo",
            "sharesOutstanding": 100
        })));
        assert_eq!(
            (q.symbol.as_str(), q.currency.as_str(), q.price),
            ("7203.T", "JPY", 3150.5)
        );
        assert_eq!(q.time.unwrap().timezone(), Tz::Asia__Tokyo);
        assert_eq!(q.shares(), 100.0);
        assert_eq!(q.raw["regularMarketPrice"], json!(3150.5));
        assert_eq!(q.market_cap, 0.0);
    }

    #[test]
    fn missing_or_zero_time_is_none_and_unknown_zone_is_utc() {
        assert!(
            Quote::from_map(map(json!({"symbol": "A", "regularMarketTime": 0})))
                .time
                .is_none()
        );
        let q = Quote::from_map(map(
            json!({"regularMarketTime": 1700000000, "exchangeTimezoneName": "Nope/Zone"}),
        ));
        assert_eq!(q.time.unwrap().timezone(), Tz::UTC);
    }
}
