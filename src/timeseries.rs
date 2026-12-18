// Estados financieros (fundamentals-timeseries): Point, timeseries_points y helpers de series.
// Autor: Luis Oyanader C + Claude
// Fecha: 2026-12-17

use chrono::{Months, Utc};
use serde_json::Value;

use crate::client::Client;
use crate::error::{Error, Result};
use crate::json::{as_f64, get_path};
use crate::messages::Msg;
use crate::util::{encode_query, path_escape};

#[derive(Debug, Clone, PartialEq)]
pub struct Point {
    pub date: String,

    pub period_type: String,

    pub currency: String,

    pub value: f64,
}

impl Client {
    pub async fn fundamentals_timeseries<S: AsRef<str>>(&self, ticker: &str, types: &[S]) -> Result<Value> {
        let now = Utc::now();
        let period2 = now.timestamp().to_string();
        let period1 = now
            .checked_sub_months(Months::new(72))
            .unwrap_or(now)
            .timestamp()
            .to_string();
        let types = types.iter().map(AsRef::as_ref).collect::<Vec<_>>().join(",");
        let escaped = path_escape(ticker);
        let build = || {
            let query = encode_query([
                ("symbol", ticker),
                ("type", types.as_str()),
                ("period1", period1.as_str()),
                ("period2", period2.as_str()),
            ]);
            format!(
                "{}/ws/fundamentals-timeseries/v1/finance/timeseries/{escaped}?{query}",
                self.base_url()
            )
        };
        let body = self.do_get_authed(&build).await?;
        serde_json::from_slice(&body).map_err(|e| {
            Error::Parse(
                Msg::TimeseriesParse {
                    ticker,
                    err: &e.to_string(),
                }
                .text(self.lang()),
            )
        })
    }

    pub async fn trailing_peg(&self, ticker: &str) -> Result<Option<f64>> {
        let data = self
            .fundamentals_timeseries(ticker, &["trailingPegRatio"])
            .await?;
        Ok(timeseries_points(&data, "trailingPegRatio")
            .first()
            .map(|p| p.value))
    }
}

pub fn timeseries_points(data: &Value, typ: &str) -> Vec<Point> {
    let mut out = Vec::new();
    let results = get_path(data, &["timeseries", "result"]).and_then(Value::as_array);
    for item in results.into_iter().flatten() {
        for e in item.get(typ).and_then(Value::as_array).into_iter().flatten() {
            let date = e.get("asOfDate").and_then(Value::as_str).unwrap_or_default();
            let value = get_path(e, &["reportedValue", "raw"]).and_then(as_f64);
            let (false, Some(value)) = (date.is_empty(), value) else {
                continue;
            };
            let text = |k: &str| e.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
            out.push(Point {
                date: date.to_string(),
                period_type: text("periodType"),
                currency: text("currencyCode"),
                value,
            });
        }
    }
    out.sort_by(|a, b| b.date.cmp(&a.date));
    out
}

pub fn latest_point(points: &[Point]) -> Option<&Point> {
    points.first()
}

pub fn point_on<'a>(points: &'a [Point], date: &str) -> Option<&'a Point> {
    points.iter().find(|p| p.date == date)
}

pub fn filter_period_type(points: &[Point], period_type: &str) -> Vec<Point> {
    points
        .iter()
        .filter(|p| p.period_type == period_type)
        .cloned()
        .collect()
}

pub fn sum_last(points: &[Point], n: usize) -> Option<f64> {
    if n < 1 || points.len() < n {
        return None;
    }
    Some(points[..n].iter().map(|p| p.value).sum())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn data() -> Value {
        json!({"timeseries": {"result": [
            {"meta": {"type": ["quarterlyTotalRevenue"]}, "quarterlyTotalRevenue": [
                {"asOfDate": "2023-12-31", "periodType": "3M", "currencyCode": "USD", "reportedValue": {"raw": 10.0, "fmt": "10"}},
                {"asOfDate": "2024-03-31", "periodType": "3M", "currencyCode": "USD", "reportedValue": {"raw": 20.0}},
                {"asOfDate": "", "periodType": "3M", "reportedValue": {"raw": 99.0}},
                {"asOfDate": "2024-06-30", "periodType": "3M"},
                null,
                {"asOfDate": "2024-06-30", "periodType": "12M", "currencyCode": "USD", "reportedValue": {"raw": 40.0}}
            ]}
        ]}})
    }

    #[test]
    fn points_are_sorted_newest_first_and_skip_incomplete() {
        let pts = timeseries_points(&data(), "quarterlyTotalRevenue");
        let dates: Vec<_> = pts.iter().map(|p| p.date.as_str()).collect();
        assert_eq!(dates, ["2024-06-30", "2024-03-31", "2023-12-31"]);
        assert_eq!(pts[0].value, 40.0);
        assert_eq!(pts[2].currency, "USD");
        assert!(timeseries_points(&data(), "otro").is_empty());
        assert!(timeseries_points(&json!({}), "x").is_empty());
    }

    #[test]
    fn helpers() {
        let pts = timeseries_points(&data(), "quarterlyTotalRevenue");
        assert_eq!(latest_point(&pts).unwrap().date, "2024-06-30");
        assert!(latest_point(&[]).is_none());
        assert_eq!(point_on(&pts, "2024-03-31").unwrap().value, 20.0);
        assert!(point_on(&pts, "1999-01-01").is_none());
        assert_eq!(filter_period_type(&pts, "3M").len(), 2);
        assert!(filter_period_type(&pts, "TTM").is_empty());
        assert_eq!(sum_last(&pts, 2), Some(60.0));
        assert_eq!(sum_last(&pts, 4), None);
        assert_eq!(sum_last(&pts, 0), None);
    }
}
