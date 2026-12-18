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

/// Máximo de resultados por página que acepta el screener de Yahoo.
pub const SCREEN_MAX_SIZE: usize = 250;

/// Tamaño de página cuando [`ScreenParams::size`] es 0.
const SCREEN_DEFAULT_SIZE: usize = 25;

#[derive(Debug, Clone, PartialEq)]
enum Operand {
    Value(Value),
    Query(Query),
}

/// Una condición del screener de Yahoo, armada con [`eq`], [`gt`], [`lt`],
/// [`gte`], [`lte`], [`btwn`], [`is_in`], [`and`] y [`or`]. Su valor por
/// defecto es una query vacía, que [`Client::screen`] rechaza.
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

/// La condición `field == v` (p. ej. `eq("region", "us")`, `eq("exchange", "NMS")`).
pub fn eq(field: &str, v: impl Into<Value>) -> Query {
    leaf("EQ", field, [v.into()])
}

/// La condición `field > v`.
pub fn gt(field: &str, v: f64) -> Query {
    leaf("GT", field, [v.into()])
}

/// La condición `field < v`.
pub fn lt(field: &str, v: f64) -> Query {
    leaf("LT", field, [v.into()])
}

/// La condición `field >= v`.
pub fn gte(field: &str, v: f64) -> Query {
    leaf("GTE", field, [v.into()])
}

/// La condición `field <= v`.
pub fn lte(field: &str, v: f64) -> Query {
    leaf("LTE", field, [v.into()])
}

/// La condición `lo <= field <= hi`.
pub fn btwn(field: &str, lo: f64, hi: f64) -> Query {
    leaf("BTWN", field, [lo.into(), hi.into()])
}

/// La condición "`field` es alguno de `vs`". Yahoo no tiene un operador
/// "is-in": se arma como [`or`] de [`eq`], igual que yfinance.
pub fn is_in<V: Into<Value>>(field: &str, vs: impl IntoIterator<Item = V>) -> Query {
    or(vs.into_iter().map(|v| eq(field, v)))
}

/// Se cumple si se cumplen todas las condiciones. Con una sola devuelve esa
/// misma; sin condiciones, una query vacía.
pub fn and(qs: impl IntoIterator<Item = Query>) -> Query {
    combine("AND", qs)
}

/// Se cumple si se cumple alguna de las condiciones (mismas reglas que [`and`]).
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
    /// Indica si la query está vacía.
    pub fn is_empty(&self) -> bool {
        self.op.is_empty()
    }

    /// Serializa la query en el formato del screener:
    /// `{"operator":"EQ","operands":["region","us"]}`. Falla si la query, o
    /// alguna de las anidadas, está vacía.
    pub fn to_json(&self) -> Result<Value> {
        if self.is_empty() {
            return Err(Error::InvalidParams("rohoo: query vacía en el screener".into()));
        }
        let operands = self
            .operands
            .iter()
            .map(|o| match o {
                Operand::Value(v) => Ok(v.clone()),
                Operand::Query(q) => q.to_json(),
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(json!({"operator": self.op, "operands": operands}))
    }
}

impl fmt::Display for Query {
    /// La query en JSON (útil para logs).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.to_json() {
            Ok(v) => write!(f, "{v}"),
            Err(_) => f.write_str("<query vacía>"),
        }
    }
}

/// Una consulta al screener ([`Client::screen`]).
#[derive(Debug, Clone, Default)]
pub struct ScreenParams {
    /// La condición; obligatoria.
    pub query: Query,
    /// "EQUITY" (por defecto), "ETF", "MUTUALFUND", etc.
    pub quote_type: String,
    /// Primer resultado a devolver (para paginar).
    pub offset: usize,
    /// Tamaño de página: 0 = 25, máximo [`SCREEN_MAX_SIZE`].
    pub size: usize,
    /// Campo de orden; vacío = "ticker". Debe existir para el `quote_type`
    /// ("intradaymarketcap" vale para EQUITY pero no para ETF, donde se usa
    /// p. ej. "fundnetassets").
    pub sort_field: String,
    /// Ordena de menor a mayor; por defecto es descendente.
    pub sort_asc: bool,
}

/// Un resultado del screener. Los campos tipados son los más usados (cero si
/// Yahoo no los manda); `raw` trae todos los campos tal cual, con los números
/// ya sin el envoltorio `{raw, fmt}`.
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
    /// regularMarketPrice
    pub price: f64,
    pub raw: Map<String, Value>,
}

/// Una página del screener.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ScreenResult {
    /// Offset de la página.
    pub start: usize,
    /// Resultados en esta página.
    pub count: usize,
    /// Resultados en total para la query.
    pub total: usize,
    pub quotes: Vec<ScreenQuote>,
}

/// Parámetros fijos de query de los dos endpoints del screener (`formatted=false`:
/// números sin el envoltorio `{raw, fmt}`).
const SCREEN_QUERY: [(&str, &str); 4] = [
    ("corsDomain", "finance.yahoo.com"),
    ("formatted", "false"),
    ("lang", "en-US"),
    ("region", "US"),
];

impl Client {
    /// Consulta el screener de Yahoo (`POST /v1/finance/screener`) y devuelve
    /// una página de resultados. Los parámetros se validan antes de tocar la
    /// red. Un error de Yahoo en el cuerpo (`{"finance":{"error":...}}`) se
    /// devuelve con su código y descripción; "too many requests" cumple
    /// `is_rate_limit()`.
    ///
    /// ```no_run
    /// use rohoo::screener::{and, eq, gte};
    /// # async fn f(c: rohoo::Client) -> rohoo::Result<()> {
    /// let res = c.screen(&rohoo::ScreenParams {
    ///     query: and([eq("region", "us"), gte("intradaymarketcap", 200e9)]),
    ///     size: 100,
    ///     sort_field: "intradaymarketcap".into(),
    ///     ..Default::default()
    /// }).await?;
    /// # Ok(()) }
    /// ```
    pub async fn screen(&self, p: &ScreenParams) -> Result<ScreenResult> {
        if p.query.is_empty() {
            return Err(Error::InvalidParams(
                "rohoo: el screener necesita una Query".into(),
            ));
        }
        let size = screen_size(p.size)?;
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
            "quoteType": quote_type, "query": p.query.to_json()?, "userId": "", "userIdType": "guid",
        });
        let raw = serde_json::to_vec(&body).map_err(|e| Error::Parse(e.to_string()))?;
        let check = finance_rate_limit("screener".into());
        let resp = self
            .authed_request(
                Method::POST,
                "/v1/finance/screener",
                &SCREEN_QUERY,
                Some(&raw),
                Some(&check),
            )
            .await;
        parse_screen("screener", resp)
    }

    /// Consulta un screener predefinido de Yahoo por su id (p. ej.
    /// `"day_gainers"`, `"day_losers"`, `"most_actives"`,
    /// `"undervalued_large_caps"`, `"aggressive_small_caps"`). Un id
    /// inexistente cumple `is_not_found()`.
    pub async fn screen_predefined(&self, id: &str, offset: usize, size: usize) -> Result<ScreenResult> {
        if id.trim().is_empty() {
            return Err(Error::InvalidParams(
                "rohoo: falta el id del screener predefinido".into(),
            ));
        }
        let size = screen_size(size)?.to_string();
        let offset = offset.to_string();
        let mut query = SCREEN_QUERY.to_vec();
        query.extend([
            ("scrIds", id),
            ("count", size.as_str()),
            ("offset", offset.as_str()),
        ]);
        let what = format!("screener {id}");
        let check = finance_rate_limit(what.clone());
        let resp = self
            .authed_request(
                Method::GET,
                "/v1/finance/screener/predefined/saved",
                &query,
                None,
                Some(&check),
            )
            .await;
        parse_screen(&what, resp)
    }
}

fn screen_size(size: usize) -> Result<usize> {
    if size > SCREEN_MAX_SIZE {
        return Err(Error::InvalidParams(format!(
            "rohoo: Yahoo limita el screener a {SCREEN_MAX_SIZE} resultados por página (pedido: {size})"
        )));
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

/// Interpreta la respuesta (o el error HTTP, cuyo cuerpo suele traer el
/// detalle en `finance.error`) de los dos endpoints del screener.
fn parse_screen(what: &str, resp: Result<Vec<u8>>) -> Result<ScreenResult> {
    let raw = match resp {
        Ok(r) => r,
        Err(err) => {
            let api = err
                .status()
                .and_then(|s| finance_error_in(s.body.as_bytes()))
                .map(|e| finance_api_error(what, &e.code, &e.description));
            return Err(match api {
                Some(api) => with_source(api, err),
                None => err,
            });
        }
    };
    let r: ScreenEnvelope = serde_json::from_slice(&raw)
        .map_err(|e| Error::Parse(format!("rohoo: no se pudo parsear la respuesta del {what}: {e}")))?;
    if let Some(e) = r.finance.error {
        return Err(finance_api_error(what, &e.code, &e.description));
    }
    let page = r
        .finance
        .result
        .and_then(|v| v.into_iter().next())
        .ok_or_else(|| Error::EmptyScreen(format!("rohoo: {what}: respuesta del screener sin resultados")))?;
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
        assert_eq!(Query::default().to_string(), "<query vacía>");
        let nested = Query {
            op: "AND",
            operands: vec![Operand::Query(Query::default()), Operand::Query(eq("a", 1))],
        };
        assert!(nested.to_json().is_err());
    }

    #[test]
    fn size_validation() {
        assert_eq!(screen_size(0).unwrap(), 25);
        assert_eq!(screen_size(250).unwrap(), 250);
        assert!(screen_size(251).is_err());
    }
}
