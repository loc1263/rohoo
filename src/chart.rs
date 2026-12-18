// Históricos de precios (endpoint v8/finance/chart): ChartParams, Bar, ChartResult y chart_range.
// Autor: Luis Oyanader C + Claude
// Fecha: 2026-12-17

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use reqwest::Method;
use serde::Deserialize;
use serde_json::Value;

use crate::bars::{at_midnight, auto_adjust, Bar, ChartMeta, ChartResult};
use crate::client::Client;
use crate::error::{chart_api_error, with_source, ApiErrorBody, Error, Result};
use crate::json::{as_f64, epoch_to_date};
use crate::lang::Lang;
use crate::messages::Msg;
use crate::util::{encode_query, path_escape};

#[derive(Debug, Clone, Default)]
pub struct ChartParams {
    pub range: Option<String>,

    pub start: Option<DateTime<Utc>>,

    pub end: Option<DateTime<Utc>>,

    pub interval: Option<String>,

    pub events: Option<String>,
}

impl ChartParams {
    pub fn with_range(range: &str, interval: &str) -> Self {
        ChartParams {
            range: Some(range.into()),
            interval: Some(interval.into()),
            ..Default::default()
        }
    }

    pub fn between(start: DateTime<Utc>, end: DateTime<Utc>, interval: &str) -> Self {
        ChartParams {
            start: Some(start),
            end: Some(end),
            interval: Some(interval.into()),
            ..Default::default()
        }
    }

    fn query(&self, now: DateTime<Utc>, lang: Lang) -> std::result::Result<String, String> {
        let interval = self.interval.as_deref().filter(|s| !s.is_empty()).unwrap_or("1d");
        let events = self
            .events
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or("div,splits");
        let range = self.range.as_deref().filter(|s| !s.is_empty());
        let mut pairs: Vec<(&str, String)> = Vec::with_capacity(4);
        match (self.start, self.end, range) {
            (Some(_), _, Some(_)) => return Err(Msg::ChartRangeXorDates.text(lang)),
            (Some(start), end, None) => {
                let end = end.unwrap_or(now);
                if end <= start {
                    return Err(Msg::ChartEndNotAfterStart {
                        end: &end.to_rfc3339(),
                        start: &start.to_rfc3339(),
                    }
                    .text(lang));
                }
                pairs.push(("period1", start.timestamp().to_string()));
                pairs.push(("period2", end.timestamp().to_string()));
            }
            (None, Some(_), _) => return Err(Msg::ChartEndNeedsStart.text(lang)),
            (None, None, Some(r)) => pairs.push(("range", r.to_string())),
            (None, None, None) => return Err(Msg::ChartMissingRange.text(lang)),
        }
        pairs.push(("interval", interval.to_string()));
        pairs.push(("events", events.to_string()));
        Ok(encode_query(pairs.iter().map(|(k, v)| (*k, v.as_str()))))
    }
}

#[derive(Deserialize, Default)]
struct ChartResponse {
    #[serde(default)]
    chart: ChartBody,
}

#[derive(Deserialize, Default)]
struct ChartBody {
    result: Option<Vec<RawResult>>,
    error: Option<ApiErrorBody>,
}

#[derive(Deserialize, Default)]
struct RawResult {
    #[serde(default)]
    meta: RawMeta,
    timestamp: Option<Vec<Option<i64>>>,
    events: Option<Value>,
    #[serde(default)]
    indicators: RawIndicators,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct RawMeta {
    symbol: Option<String>,
    currency: Option<String>,
    instrument_type: Option<String>,
    exchange_timezone_name: Option<String>,
}

#[derive(Deserialize, Default)]
struct RawIndicators {
    quote: Option<Vec<RawQuote>>,
    adjclose: Option<Vec<RawAdj>>,
}

#[derive(Deserialize, Default)]
struct RawQuote {
    open: Option<Vec<Option<f64>>>,
    high: Option<Vec<Option<f64>>>,
    low: Option<Vec<Option<f64>>>,
    close: Option<Vec<Option<f64>>>,
    volume: Option<Vec<Option<f64>>>,
}

#[derive(Deserialize, Default)]
struct RawAdj {
    adjclose: Option<Vec<Option<f64>>>,
}

fn parse_chart_body(body: &[u8]) -> Option<ChartResponse> {
    serde_json::from_slice(body).ok()
}

fn at(arr: &[Option<f64>], i: usize) -> Option<f64> {
    arr.get(i).copied().flatten()
}

impl Client {
    pub async fn chart_range(&self, ticker: &str, p: &ChartParams) -> Result<ChartResult> {
        let lang = self.lang();
        let query = p
            .query(Utc::now(), lang)
            .map_err(|e| Error::InvalidParams(Msg::ChartError { ticker, msg: &e }.text(lang)))?;
        let escaped = path_escape(ticker);
        let build = || format!("{}/v8/finance/chart/{escaped}?{query}", self.base_url());
        let check = |b: &[u8]| {
            let e = parse_chart_body(b)?.chart.error?;
            Some(chart_api_error(ticker, &e.code, &e.description, lang))
        };
        let body = match self
            .do_authed_check(&Method::GET, &build, None, Some(&check))
            .await
        {
            Ok(b) => b,
            Err(err) => {
                let api = err
                    .status()
                    .and_then(|s| parse_chart_body(s.body.as_bytes()))
                    .and_then(|r| r.chart.error)
                    .map(|e| chart_api_error(ticker, &e.code, &e.description, lang));
                return Err(match api {
                    Some(api) => with_source(api, err),
                    None => err,
                });
            }
        };
        let parsed =
            parse_chart_body(&body).ok_or_else(|| Error::Parse(Msg::ChartParse { ticker }.text(lang)))?;
        parsed.into_result(ticker, lang)
    }

    pub async fn daily_bars(
        &self,
        ticker: &str,
        start: DateTime<Utc>,
        end: DateTime<Utc>,
    ) -> Result<Vec<Bar>> {
        let res = self
            .chart_range(ticker, &ChartParams::between(start, end, "1d"))
            .await?;
        let bars = at_midnight(&auto_adjust(&res.bars));
        if bars.is_empty() {
            return Err(Error::NotFound {
                message: Msg::ChartNoDailyBars {
                    ticker,
                    start: &start.format("%Y-%m-%d").to_string(),
                    end: &end.format("%Y-%m-%d").to_string(),
                }
                .text(self.lang()),
                source: None,
            });
        }
        Ok(bars)
    }
}

impl ChartResponse {
    fn into_result(self, ticker: &str, lang: Lang) -> Result<ChartResult> {
        if let Some(e) = self.chart.error {
            return Err(chart_api_error(ticker, &e.code, &e.description, lang));
        }
        let res = self
            .chart
            .result
            .unwrap_or_default()
            .into_iter()
            .next()
            .ok_or_else(|| Error::NotFound {
                message: Msg::ChartEmpty { ticker }.text(lang),
                source: None,
            })?;

        let tz_name = res.meta.exchange_timezone_name.unwrap_or_default();
        let location = load_location(&tz_name);
        let meta = ChartMeta {
            symbol: res.meta.symbol.unwrap_or_default(),
            currency: res.meta.currency.unwrap_or_default(),
            instrument_type: res.meta.instrument_type.unwrap_or_default(),
            exchange_timezone_name: tz_name,
            location,
        };
        let (dividends, splits) = parse_events(res.events.as_ref());

        let quote = res
            .indicators
            .quote
            .and_then(|q| q.into_iter().next())
            .unwrap_or_default();
        let closes = quote.close.unwrap_or_default();
        let mut adjs = res
            .indicators
            .adjclose
            .and_then(|a| a.into_iter().next())
            .and_then(|a| a.adjclose)
            .unwrap_or_default();

        if adjs.is_empty() {
            adjs = closes.clone();
        }
        let (opens, highs, lows, volumes) = (
            quote.open.unwrap_or_default(),
            quote.high.unwrap_or_default(),
            quote.low.unwrap_or_default(),
            quote.volume.unwrap_or_default(),
        );

        let timestamps = res.timestamp.unwrap_or_default();
        let mut bars = Vec::with_capacity(timestamps.len());
        for (i, ts) in timestamps.iter().enumerate() {
            let Some(utc) = ts.and_then(|t| DateTime::from_timestamp(t, 0)) else {
                continue;
            };
            let Some(adj) = at(&adjs, i) else {
                continue;
            };
            bars.push(Bar {
                time: utc.with_timezone(&location),
                open: at(&opens, i).unwrap_or(f64::NAN),
                high: at(&highs, i).unwrap_or(f64::NAN),
                low: at(&lows, i).unwrap_or(f64::NAN),
                close: at(&closes, i).unwrap_or(f64::NAN),
                adj_close: adj,
                volume: at(&volumes, i).unwrap_or(f64::NAN),
            });
        }
        Ok(ChartResult {
            meta,
            bars,
            dividends,
            splits,
        })
    }
}

pub(crate) fn parse_events(events: Option<&Value>) -> (BTreeMap<String, f64>, BTreeMap<String, f64>) {
    let mut dividends = BTreeMap::new();
    let mut splits = BTreeMap::new();
    let Some(events) = events else {
        return (dividends, splits);
    };
    if let Some(divs) = events.get("dividends").and_then(Value::as_object) {
        for d in divs.values().filter(|d| d.is_object()) {
            let amount = d.get("amount").and_then(as_f64).unwrap_or(0.0);
            dividends.insert(epoch_to_date(&d["date"]), amount);
        }
    }
    if let Some(sp) = events.get("splits").and_then(Value::as_object) {
        for s in sp.values().filter(|s| s.is_object()) {
            let num = s.get("numerator").and_then(as_f64).unwrap_or(0.0);
            let den = s.get("denominator").and_then(as_f64).unwrap_or(0.0);
            if den != 0.0 {
                splits.insert(epoch_to_date(&s["date"]), num / den);
            }
        }
    }
    (dividends, splits)
}

fn load_location(name: &str) -> Tz {
    name.parse().unwrap_or(Tz::UTC)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn utc(y: i32, m: u32, d: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, m, d, 0, 0, 0).unwrap()
    }

    #[test]
    fn query_with_range_uses_defaults() {
        let p = ChartParams {
            range: Some("1y".into()),
            ..Default::default()
        };
        assert_eq!(
            p.query(utc(2026, 1, 1), Lang::En).unwrap(),
            "range=1y&interval=1d&events=div%2Csplits"
        );
    }

    #[test]
    fn query_with_dates() {
        let p = ChartParams {
            start: Some(utc(2020, 1, 1)),
            end: Some(utc(2024, 6, 1)),
            interval: Some("1mo".into()),
            events: Some("div,split".into()),
            ..Default::default()
        };
        assert_eq!(
            p.query(utc(2026, 1, 1), Lang::En).unwrap(),
            "period1=1577836800&period2=1717200000&interval=1mo&events=div%2Csplit"
        );
    }

    #[test]
    fn end_defaults_to_now() {
        let p = ChartParams {
            start: Some(utc(2020, 1, 1)),
            ..Default::default()
        };
        assert!(p
            .query(utc(2020, 1, 2), Lang::En)
            .unwrap()
            .contains("period2=1577923200"));
    }

    #[test]
    fn query_validation() {
        let now = utc(2026, 1, 1);
        let both = ChartParams {
            range: Some("1y".into()),
            start: Some(utc(2020, 1, 1)),
            ..Default::default()
        };
        assert!(both.query(now, Lang::Es).unwrap_err().contains("excluyentes"));
        let end_only = ChartParams {
            end: Some(now),
            ..Default::default()
        };
        assert!(end_only
            .query(now, Lang::Es)
            .unwrap_err()
            .contains("end requiere start"));
        let backwards = ChartParams {
            start: Some(now),
            end: Some(utc(2020, 1, 1)),
            ..Default::default()
        };
        assert!(backwards.query(now, Lang::Es).unwrap_err().contains("posterior"));
        assert!(ChartParams::default()
            .query(now, Lang::Es)
            .unwrap_err()
            .contains("falta range"));
        let localized: Vec<String> = Lang::ALL
            .iter()
            .map(|l| ChartParams::default().query(now, *l).unwrap_err())
            .collect();
        assert!(localized
            .iter()
            .enumerate()
            .all(|(i, a)| localized[i + 1..].iter().all(|b| a != b)));
    }

    #[test]
    fn events_parse_dividends_and_splits() {
        let ev = serde_json::json!({
            "dividends": {"1": {"amount": 1.5, "date": 1709251200}},
            "splits": {"1": {"date": 1700000000, "numerator": 4, "denominator": 1},
                       "2": {"date": 1700100000, "numerator": 1, "denominator": 0}}
        });
        let (d, s) = parse_events(Some(&ev));
        assert_eq!(d["2024-03-01"], 1.5);
        assert_eq!(s.len(), 1);
        assert_eq!(s["2023-11-14"], 4.0);
        assert!(parse_events(None).0.is_empty());
    }
}
