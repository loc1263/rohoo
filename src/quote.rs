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
use crate::messages::Msg;

pub const QUOTE_BATCH_SIZE: usize = 100;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Quote {
    pub symbol: String,
    pub short_name: String,
    pub long_name: String,

    pub quote_type: String,
    pub exchange: String,
    pub full_exchange_name: String,

    pub currency: String,

    pub market_state: String,

    pub price: f64,

    pub previous_close: f64,

    pub change: f64,

    pub change_percent: f64,

    pub open: f64,

    pub day_high: f64,

    pub day_low: f64,

    pub volume: f64,

    pub market_cap: f64,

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
    pub async fn quotes<S: AsRef<str>>(&self, symbols: &[S]) -> Result<Vec<Quote>> {
        match self.quotes_partial(symbols).await {
            (out, None) => Ok(out),
            (_, Some(e)) => Err(e),
        }
    }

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
            format!("quote {}", batch[0])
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
        let lang = self.lang();
        let check = finance_rate_limit(what.clone(), lang);
        let raw = match self
            .authed_request(Method::GET, "/v7/finance/quote", &query, None, Some(&check))
            .await
        {
            Ok(r) => r,
            Err(err) => {
                let api = err
                    .status()
                    .and_then(|s| finance_error_in(s.body.as_bytes()))
                    .map(|e| finance_api_error(&what, &e.code, &e.description, lang));
                return Err(match api {
                    Some(api) => with_source(api, err),
                    None => err,
                });
            }
        };
        let r: QuoteEnvelope = serde_json::from_slice(&raw).map_err(|e| {
            Error::Parse(
                Msg::ResponseParse {
                    what: &what,
                    err: &e.to_string(),
                }
                .text(lang),
            )
        })?;
        if let Some(e) = r.quote_response.error {
            return Err(finance_api_error(&what, &e.code, &e.description, lang));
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

    pub fn shares(&self) -> f64 {
        shares_outstanding(&self.raw)
    }
}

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
