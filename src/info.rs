// Datos de la empresa (quoteSummary): quote_summary, Info, flatten_info y sus opciones.
// Autor: Luis Oyanader C + Claude
// Fecha: 2026-12-17

use serde::Deserialize;
use serde_json::{Map, Value};

use crate::client::Client;
use crate::error::{quote_summary_api_error, Error, Result};
use crate::json::{as_f64, raw_value};
use crate::messages::Msg;
use crate::util::{encode_query, path_escape};

pub fn info_modules() -> Vec<String> {
    [
        "summaryDetail",
        "price",
        "defaultKeyStatistics",
        "financialData",
        "assetProfile",
        "quoteType",
    ]
    .map(String::from)
    .to_vec()
}

#[derive(Debug, Clone, Default)]
pub struct InfoOptions {
    modules: Option<Vec<String>>,
    percent_yield: bool,
    trailing_peg: bool,
}

impl InfoOptions {
    pub fn modules<I, S>(mut self, modules: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.modules = Some(modules.into_iter().map(Into::into).collect());
        self
    }

    pub fn percent_yield(mut self) -> Self {
        self.percent_yield = true;
        self
    }

    pub fn trailing_peg(mut self) -> Self {
        self.trailing_peg = true;
        self
    }

    fn module_list(&self) -> Vec<String> {
        self.modules.clone().unwrap_or_else(info_modules)
    }
}

#[derive(Deserialize)]
struct SummaryEnvelope {
    #[serde(rename = "quoteSummary")]
    quote_summary: SummaryBody,
}

#[derive(Deserialize)]
struct SummaryBody {
    result: Option<Vec<Map<String, Value>>>,
    error: Option<Value>,
}

impl Client {
    pub async fn quote_summary<S: AsRef<str>>(
        &self,
        ticker: &str,
        modules: &[S],
    ) -> Result<Map<String, Value>> {
        self.ensure_crumb()
            .await
            .map_err(|e| Error::context(Msg::QuoteSummaryContext { ticker }.text(self.lang()), e))?;
        let modules = modules.iter().map(AsRef::as_ref).collect::<Vec<_>>().join(",");
        let escaped = path_escape(ticker);
        let build = || {
            let query = encode_query([("modules", modules.as_str()), ("crumb", self.crumb().as_str())]);
            format!("{}/v10/finance/quoteSummary/{escaped}?{query}", self.base_url())
        };
        let body = self.do_get_authed(&build).await?;
        let parsed: SummaryEnvelope = serde_json::from_slice(&body).map_err(|e| {
            Error::Parse(
                Msg::QuoteSummaryParse {
                    ticker,
                    err: &e.to_string(),
                }
                .text(self.lang()),
            )
        })?;
        if let Some(e) = parsed.quote_summary.error.filter(|e| !e.is_null()) {
            return Err(quote_summary_api_error(ticker, &e, self.lang()));
        }
        let mut merged = Map::new();
        for r in parsed.quote_summary.result.unwrap_or_default() {
            merged.extend(r);
        }
        Ok(merged)
    }

    pub async fn info(&self, ticker: &str, opts: &InfoOptions) -> Result<Map<String, Value>> {
        let qs = self.quote_summary(ticker, &opts.module_list()).await?;
        let mut info = flatten_info(&qs, opts);
        if opts.trailing_peg {
            if let Ok(Some(v)) = self.trailing_peg(ticker).await {
                info.insert("trailingPegRatio".into(), Value::from(v));
            }
        }
        Ok(info)
    }
}

pub fn flatten_info(qs: &Map<String, Value>, opts: &InfoOptions) -> Map<String, Value> {
    let mut out = Map::new();
    for module in opts.module_list() {
        let Some(m) = qs.get(&module).and_then(Value::as_object) else {
            continue;
        };
        for (k, v) in m {
            if out.contains_key(k) {
                continue;
            }
            let rv = raw_value(v);
            if !rv.is_null() {
                out.insert(k.clone(), rv);
            }
        }
    }
    if opts.percent_yield {
        let y = out
            .get("dividendYield")
            .and_then(as_f64)
            .or_else(|| out.get("yield").and_then(as_f64));
        if let Some(f) = y {
            out.insert("dividendYield".into(), Value::from(f * 100.0));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn qs(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn first_module_wins_and_raw_is_unwrapped() {
        let q = qs(json!({
            "summaryDetail": {"forwardPE": {"raw": 11.2, "fmt": "11.2"}, "beta": {"raw": 1.1}},
            "defaultKeyStatistics": {"forwardPE": {"raw": 11836}, "sharesOutstanding": {"raw": 5}},
            "assetProfile": {"sector": "Tech", "empty": null, "noRaw": {"fmt": "x"}},
            "ignored": {"x": 1}
        }));
        let info = flatten_info(&q, &InfoOptions::default());
        assert_eq!(info["forwardPE"], json!(11.2));
        assert_eq!(info["sharesOutstanding"], json!(5));
        assert_eq!(info["sector"], json!("Tech"));
        assert!(!info.contains_key("empty") && !info.contains_key("noRaw") && !info.contains_key("x"));
    }

    #[test]
    fn custom_modules_change_priority() {
        let q = qs(json!({"a": {"k": 1}, "b": {"k": 2, "z": 3}}));
        let info = flatten_info(&q, &InfoOptions::default().modules(["b", "a"]));
        assert_eq!(info["k"], json!(2));
        assert_eq!(info["z"], json!(3));
    }

    #[test]
    fn percent_yield_uses_dividend_yield_then_yield() {
        let opts = InfoOptions::default().percent_yield();
        let a = flatten_info(
            &qs(json!({"summaryDetail": {"dividendYield": {"raw": 0.0279}}})),
            &opts,
        );
        assert!((a["dividendYield"].as_f64().unwrap() - 2.79).abs() < 1e-9);
        let etf = flatten_info(
            &qs(json!({"defaultKeyStatistics": {"yield": {"raw": 0.01}}})),
            &opts,
        );
        assert!((etf["dividendYield"].as_f64().unwrap() - 1.0).abs() < 1e-9);
        let none = flatten_info(&qs(json!({"summaryDetail": {}})), &opts);
        assert!(!none.contains_key("dividendYield"));
        let plain = flatten_info(
            &qs(json!({"summaryDetail": {"dividendYield": {"raw": 0.0279}}})),
            &InfoOptions::default(),
        );
        assert_eq!(plain["dividendYield"], json!(0.0279));
    }

    #[test]
    fn default_modules_are_a_fresh_copy() {
        let mut m = info_modules();
        m.clear();
        assert_eq!(info_modules().len(), 6);
    }
}
