// Screener de Yahoo: constructor de consultas (eq, gt, and, or...), screen y screen_predefined.
// Autor: Luis Oyanader C + Claude
// Fecha: 2026-12-17

use std::fmt;

use reqwest::Method;
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::client::Client;
use crate::error::{
    finance_api_error, finance_error_in, finance_rate_limit, with_source, ApiErrorBody, Error, Result,
};
use crate::json::{as_f64, raw_value};
use crate::lang::Lang;
use crate::messages::Msg;

pub const SCREEN_MAX_SIZE: usize = 250;

const SCREEN_DEFAULT_SIZE: usize = 25;

#[derive(Debug, Clone, PartialEq)]
enum Operand {
    Value(Value),
    Query(Query),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Query {
    op: &'static str,
    operands: Vec<Operand>,
}

fn leaf(op: &'static str, field: &str, values: impl IntoIterator<Item = Value>) -> Query {
    let operands = std::iter::once(Value::from(field))
        .chain(values)
        .map(Operand::Value)
        .collect();
    Query { op, operands }
}

pub fn eq(field: &str, v: impl Into<Value>) -> Query {
    leaf("EQ", field, [v.into()])
}

pub fn gt(field: &str, v: f64) -> Query {
    leaf("GT", field, [v.into()])
}

pub fn lt(field: &str, v: f64) -> Query {
    leaf("LT", field, [v.into()])
}

pub fn gte(field: &str, v: f64) -> Query {
    leaf("GTE", field, [v.into()])
}

pub fn lte(field: &str, v: f64) -> Query {
    leaf("LTE", field, [v.into()])
}

pub fn btwn(field: &str, lo: f64, hi: f64) -> Query {
    leaf("BTWN", field, [lo.into(), hi.into()])
}

pub fn is_in<V: Into<Value>>(field: &str, vs: impl IntoIterator<Item = V>) -> Query {
    or(vs.into_iter().map(|v| eq(field, v)))
}

pub fn and(qs: impl IntoIterator<Item = Query>) -> Query {
    combine("AND", qs)
}

pub fn or(qs: impl IntoIterator<Item = Query>) -> Query {
    combine("OR", qs)
}

fn combine(op: &'static str, qs: impl IntoIterator<Item = Query>) -> Query {
    let mut qs: Vec<Query> = qs.into_iter().collect();
    match qs.len() {
        0 => Query::default(),
        1 => qs.remove(0),
        _ => Query {
            op,
            operands: qs.into_iter().map(Operand::Query).collect(),
        },
    }
}

impl Query {
    pub fn is_empty(&self) -> bool {
        self.op.is_empty()
    }

    pub fn to_json(&self) -> Result<Value> {
        self.to_json_in(Lang::default())
    }

    pub fn to_json_in(&self, lang: Lang) -> Result<Value> {
        if self.is_empty() {
            return Err(Error::InvalidParams(Msg::ScreenerEmptyQuery.text(lang)));
        }
        let operands = self
            .operands
            .iter()
            .map(|o| match o {
                Operand::Value(v) => Ok(v.clone()),
                Operand::Query(q) => q.to_json_in(lang),
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(json!({"operator": self.op, "operands": operands}))
    }
}

impl fmt::Display for Query {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.to_json() {
            Ok(v) => write!(f, "{v}"),
            Err(_) => f.write_str("<empty query>"),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ScreenParams {
    pub query: Query,

    pub quote_type: String,

    pub offset: usize,

    pub size: usize,

    pub sort_field: String,

    pub sort_asc: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ScreenQuote {
    pub symbol: String,
    pub short_name: String,
    pub long_name: String,
    pub quote_type: String,
    pub exchange: String,
    pub full_exchange_name: String,
    pub region: String,
    pub currency: String,
    pub market_cap: f64,

    pub price: f64,
    pub raw: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ScreenResult {
    pub start: usize,

    pub count: usize,

    pub total: usize,
    pub quotes: Vec<ScreenQuote>,
}

const SCREEN_QUERY: [(&str, &str); 4] = [
    ("corsDomain", "finance.yahoo.com"),
    ("formatted", "false"),
    ("lang", "en-US"),
    ("region", "US"),
];

impl Client {
    pub async fn screen(&self, p: &ScreenParams) -> Result<ScreenResult> {
        let lang = self.lang();
        if p.query.is_empty() {
            return Err(Error::InvalidParams(Msg::ScreenerNeedsQuery.text(lang)));
        }
        let size = screen_size(p.size, lang)?;
        let quote_type = if p.quote_type.is_empty() {
            "EQUITY"
        } else {
            &p.quote_type
        };
        let sort_field = if p.sort_field.is_empty() {
            "ticker"
        } else {
            &p.sort_field
        };
        let body = json!({
            "offset": p.offset, "size": size, "sortField": sort_field,
            "sortType": if p.sort_asc { "ASC" } else { "DESC" },
            "quoteType": quote_type, "query": p.query.to_json_in(lang)?, "userId": "", "userIdType": "guid",
        });
        let raw = serde_json::to_vec(&body).map_err(|e| Error::Parse(e.to_string()))?;
        let check = finance_rate_limit("screener".into(), lang);
        let resp = self
            .authed_request(
                Method::POST,
                "/v1/finance/screener",
                &SCREEN_QUERY,
                Some(&raw),
                Some(&check),
            )
            .await;
        parse_screen("screener", resp, lang)
    }

    pub async fn screen_predefined(&self, id: &str, offset: usize, size: usize) -> Result<ScreenResult> {
        let lang = self.lang();
        if id.trim().is_empty() {
            return Err(Error::InvalidParams(Msg::ScreenerMissingId.text(lang)));
        }
        let size = screen_size(size, lang)?.to_string();
        let offset = offset.to_string();
        let mut query = SCREEN_QUERY.to_vec();
        query.extend([
            ("scrIds", id),
            ("count", size.as_str()),
            ("offset", offset.as_str()),
        ]);
        let what = format!("screener {id}");
        let check = finance_rate_limit(what.clone(), lang);
        let resp = self
            .authed_request(
                Method::GET,
                "/v1/finance/screener/predefined/saved",
                &query,
                None,
                Some(&check),
            )
            .await;
        parse_screen(&what, resp, lang)
    }
}

fn screen_size(size: usize, lang: Lang) -> Result<usize> {
    if size > SCREEN_MAX_SIZE {
        return Err(Error::InvalidParams(
            Msg::ScreenSizeTooBig {
                max: SCREEN_MAX_SIZE,
                size,
            }
            .text(lang),
        ));
    }
    Ok(if size == 0 { SCREEN_DEFAULT_SIZE } else { size })
}

#[derive(Deserialize)]
struct ScreenEnvelope {
    finance: ScreenFinance,
}

#[derive(Deserialize)]
struct ScreenFinance {
    result: Option<Vec<ScreenPage>>,
    error: Option<ApiErrorBody>,
}

#[derive(Deserialize)]
struct ScreenPage {
    #[serde(default)]
    start: usize,
    #[serde(default)]
    count: usize,
    #[serde(default)]
    total: usize,
    #[serde(default)]
    quotes: Vec<Map<String, Value>>,
}

fn parse_screen(what: &str, resp: Result<Vec<u8>>, lang: Lang) -> Result<ScreenResult> {
    let raw = match resp {
        Ok(r) => r,
        Err(err) => {
            let api = err
                .status()
                .and_then(|s| finance_error_in(s.body.as_bytes()))
                .map(|e| finance_api_error(what, &e.code, &e.description, lang));
            return Err(match api {
                Some(api) => with_source(api, err),
                None => err,
            });
        }
    };
    let r: ScreenEnvelope = serde_json::from_slice(&raw).map_err(|e| {
        Error::Parse(
            Msg::ResponseParse {
                what,
                err: &e.to_string(),
            }
            .text(lang),
        )
    })?;
    if let Some(e) = r.finance.error {
        return Err(finance_api_error(what, &e.code, &e.description, lang));
    }
    let page = r
        .finance
        .result
        .and_then(|v| v.into_iter().next())
        .ok_or_else(|| Error::EmptyScreen(Msg::ScreenEmptyResponse { what }.text(lang)))?;
    Ok(ScreenResult {
        start: page.start,
        count: page.count,
        total: page.total,
        quotes: page.quotes.into_iter().map(ScreenQuote::from_map).collect(),
    })
}

impl ScreenQuote {
    fn from_map(mut m: Map<String, Value>) -> ScreenQuote {
        for v in m.values_mut() {
            *v = raw_value(v);
        }
        let text = |k: &str| m.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        let num = |k: &str| m.get(k).and_then(as_f64).unwrap_or(0.0);
        ScreenQuote {
            symbol: text("symbol"),
            short_name: text("shortName"),
            long_name: text("longName"),
            quote_type: text("quoteType"),
            exchange: text("exchange"),
            full_exchange_name: text("fullExchangeName"),
            region: text("region"),
            currency: text("currency"),
            market_cap: num("marketCap"),
            price: num("regularMarketPrice"),
            raw: m,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaf_queries_serialize_in_the_screener_format() {
        assert_eq!(
            eq("region", "us").to_string(),
            r#"{"operands":["region","us"],"operator":"EQ"}"#
        );
        assert_eq!(
            btwn("pe", 1.0, 2.5).to_json().unwrap()["operands"],
            json!(["pe", 1.0, 2.5])
        );
        assert_eq!(gt("a", 1.0).to_json().unwrap()["operator"], "GT");
        assert_eq!(lt("a", 1.0).to_json().unwrap()["operator"], "LT");
        assert_eq!(gte("a", 1.0).to_json().unwrap()["operator"], "GTE");
        assert_eq!(lte("a", 1.0).to_json().unwrap()["operator"], "LTE");
    }

    #[test]
    fn combinators() {
        assert!(and([]).is_empty());
        assert_eq!(and([eq("a", 1)]), eq("a", 1));
        let q = and([
            eq("region", "us"),
            or([eq("exchange", "NMS"), eq("exchange", "NYQ")]),
        ]);
        let j = q.to_json().unwrap();
        assert_eq!(j["operator"], "AND");
        assert_eq!(j["operands"][1]["operator"], "OR");
        assert_eq!(
            j["operands"][1]["operands"][0]["operands"],
            json!(["exchange", "NMS"])
        );
    }

    #[test]
    fn is_in_builds_an_or_of_eqs() {
        let j = is_in("exchange", ["NMS", "NYQ"]).to_json().unwrap();
        assert_eq!(j["operator"], "OR");
        assert_eq!(j["operands"].as_array().unwrap().len(), 2);
        assert_eq!(is_in("exchange", ["NMS"]), eq("exchange", "NMS"));
        assert!(is_in::<&str>("exchange", []).is_empty());
    }

    #[test]
    fn empty_queries_fail_to_serialize() {
        assert!(Query::default().to_json().is_err());
        assert_eq!(Query::default().to_string(), "<empty query>");
        let nested = Query {
            op: "AND",
            operands: vec![Operand::Query(Query::default()), Operand::Query(eq("a", 1))],
        };
        assert!(nested.to_json().is_err());
    }

    #[test]
    fn size_validation() {
        assert_eq!(screen_size(0, Lang::En).unwrap(), 25);
        assert_eq!(screen_size(250, Lang::En).unwrap(), 250);
        assert!(screen_size(251, Lang::En).is_err());
    }
}
