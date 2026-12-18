// Tests de chart_range y daily_bars contra un servidor Yahoo falso, con respuestas grabadas de Yahoo.
// Autor: Luis Oyanader C + Claude
// Fecha: 2026-12-17

mod common;

use chrono::{Datelike, TimeZone, Timelike, Utc};
use chrono_tz::Tz;
use common::*;
use rohoo::{Bar, ChartParams, Error};
use wiremock::matchers::{method, path};
use wiremock::Mock;

const CHART_JSON: &str = r#"{"chart":{"result":[{
  "meta":{"symbol":"AAPL","currency":"USD","instrumentType":"EQUITY","exchangeTimezoneName":"America/New_York"},
  "timestamp":[1700000000,1700086400],
  "indicators":{"quote":[{"open":[1,2],"high":[2,3],"low":[0.5,1],"close":[1.5,2.5],"volume":[100,200]}],
                "adjclose":[{"adjclose":[0.75,2.5]}]}}],"error":null}}"#;

#[tokio::test]
async fn sends_periods_and_events_and_parses_the_monthly_fixture() {
    let s = server().await;
    serve(&s, "/v8/finance/chart/SPY", fixture("chart_monthly_ny.json")).await;
    let start = Utc.with_ymd_and_hms(2020, 1, 1, 0, 0, 0).unwrap();
    let end = Utc.with_ymd_and_hms(2024, 6, 1, 0, 0, 0).unwrap();
    let mut p = ChartParams::between(start, end, "1mo");
    p.events = Some("div,split".into());

    let res = client(&s).await.chart_range("SPY", &p).await.unwrap();

    let reqs = s.received_requests().await.unwrap();
    let r = reqs
        .iter()
        .find(|r| r.url.path() == "/v8/finance/chart/SPY")
        .unwrap();
    assert_eq!(query_of(r, "range"), None);
    assert_eq!(query_of(r, "period1").as_deref(), Some("1577836800"));
    assert_eq!(query_of(r, "period2").as_deref(), Some("1717200000"));
    assert_eq!(query_of(r, "interval").as_deref(), Some("1mo"));
    assert_eq!(query_of(r, "events").as_deref(), Some("div,split"));

    assert_eq!(
        (
            res.meta.symbol.as_str(),
            res.meta.currency.as_str(),
            res.meta.instrument_type.as_str()
        ),
        ("SPY", "USD", "ETF")
    );
    assert_eq!(res.meta.location, Tz::America__New_York);
    // El fixture trae 6 barras: febrero tiene adjclose null (close 480) y mayo ambos null.
    assert_eq!(res.bars.len(), 4);
    assert!(res.bars.iter().all(|b| b.time.month() != 2 && b.close != 480.0));
    let first = res.bars[0].time;
    assert_eq!(
        (first.timezone(), first.day(), first.hour()),
        (Tz::America__New_York, 1, 0)
    );
    assert_eq!(res.dividends["2024-03-01"], 1.5);
}

#[tokio::test]
async fn uses_range_when_given() {
    let s = server().await;
    serve(&s, "/v8/finance/chart/AAPL", CHART_JSON).await;
    client(&s)
        .await
        .chart_range("AAPL", &ChartParams::with_range("5y", "1wk"))
        .await
        .unwrap();
    let reqs = s.received_requests().await.unwrap();
    let r = reqs
        .iter()
        .find(|r| r.url.path() == "/v8/finance/chart/AAPL")
        .unwrap();
    assert_eq!(query_of(r, "range").as_deref(), Some("5y"));
    assert_eq!(query_of(r, "period1"), None);
    assert_eq!(query_of(r, "interval").as_deref(), Some("1wk"));
    assert_eq!(query_of(r, "events").as_deref(), Some("div,splits"));
}

#[tokio::test]
async fn monthly_uses_the_exchange_calendar_month() {
    let s = server().await;
    serve(
        &s,
        "/v8/finance/chart/7203.T",
        fixture("chart_monthly_tokyo.json"),
    )
    .await;
    let res = client(&s)
        .await
        .chart_range("7203.T", &ChartParams::with_range("1y", "1mo"))
        .await
        .unwrap();
    assert_eq!(res.meta.location, Tz::Asia__Tokyo);
    let (dates, adj) = res.monthly();
    // La barra del 29 de febrero 15:00 UTC es el 1 de marzo en Tokio.
    assert_eq!(
        dates,
        vec![
            Utc.with_ymd_and_hms(2024, 3, 1, 0, 0, 0).unwrap(),
            Utc.with_ymd_and_hms(2024, 4, 1, 0, 0, 0).unwrap()
        ]
    );
    // Hay dos barras de abril: gana la de time más reciente.
    assert_eq!(adj, vec![3000.0, 3150.0]);
}

#[tokio::test]
async fn auto_adjusted_scales_with_adjclose() {
    let s = server().await;
    serve(&s, "/v8/finance/chart/AAPL", CHART_JSON).await;
    let res = client(&s)
        .await
        .chart_range("AAPL", &ChartParams::with_range("1y", "1d"))
        .await
        .unwrap();
    assert_eq!(res.bars.len(), 2);
    let adj = res.auto_adjusted();
    assert_eq!(
        (adj[0].open, adj[0].high, adj[0].low, adj[0].close),
        (0.5, 1.0, 0.25, 0.75)
    );
    assert_eq!(adj[1].close, 2.5);
    assert_eq!(res.bars[0].close, 1.5, "no modifica las barras originales");
}

#[tokio::test]
async fn errors_in_the_body_are_classified() {
    let cases = [
        ("chart_not_found.json", 404, "not_found"),
        ("chart_not_found.json", 200, "not_found"),
        ("chart_too_many.json", 200, "rate_limit"),
    ];
    for (file, status, want) in cases {
        let s = server().await;
        Mock::given(method("GET"))
            .and(path("/v8/finance/chart/ZZZZ"))
            .respond_with(json_response(status, fixture(file)))
            .mount(&s)
            .await;
        let err = client(&s)
            .await
            .chart_range("ZZZZ", &ChartParams::with_range("1y", "1d"))
            .await
            .unwrap_err();
        match want {
            "not_found" => assert!(err.is_not_found(), "{file} HTTP {status}: {err}"),
            _ => assert!(err.is_rate_limit(), "{file} HTTP {status}: {err}"),
        }
        if status == 404 {
            assert_eq!(err.status().unwrap().status_code, 404, "conserva el error HTTP");
        }
    }
}

#[tokio::test]
async fn empty_result_is_not_found_and_garbage_is_a_parse_error() {
    let s = server().await;
    serve(
        &s,
        "/v8/finance/chart/EMPTY",
        r#"{"chart":{"result":[],"error":null}}"#,
    )
    .await;
    serve(
        &s,
        "/v8/finance/chart/NULL",
        r#"{"chart":{"result":null,"error":null}}"#,
    )
    .await;
    serve(&s, "/v8/finance/chart/JUNK", "no es json").await;
    let c = client(&s).await;
    let p = ChartParams::with_range("1y", "1d");
    assert!(c.chart_range("EMPTY", &p).await.unwrap_err().is_not_found());
    assert!(c.chart_range("NULL", &p).await.unwrap_err().is_not_found());
    let err = c.chart_range("JUNK", &p).await.unwrap_err();
    assert!(
        matches!(err, Error::Parse(_)) && err.to_string().contains("no se pudo parsear chart de JUNK"),
        "{err}"
    );
}

#[tokio::test]
async fn null_fields_become_nan_and_unknown_zone_is_utc() {
    let s = server().await;
    serve(
        &s,
        "/v8/finance/chart/X",
        r#"{"chart":{"result":[{"meta":{"symbol":"X","exchangeTimezoneName":"Zona/Inexistente"},
            "timestamp":[null,1700000000,1700086400],
            "indicators":{"quote":[{"open":[null,null,5],"high":[null,null,6],"low":[null,null,4],
                                     "close":[null,null,5.5],"volume":[null,null,null]}],
                          "adjclose":[{"adjclose":[null,10,11]}]}}],"error":null}}"#,
    )
    .await;
    let res = client(&s)
        .await
        .chart_range("X", &ChartParams::with_range("1y", "1d"))
        .await
        .unwrap();
    assert_eq!(res.meta.location, Tz::UTC);
    assert_eq!(res.bars.len(), 2);
    let b: &Bar = &res.bars[0];
    assert_eq!(b.adj_close, 10.0);
    assert!(b.open.is_nan() && b.close.is_nan() && b.volume.is_nan());
    assert_eq!(res.bars[1].close, 5.5);
    assert!(res.bars[1].volume.is_nan());
}

#[tokio::test]
async fn without_adjclose_the_close_is_used_and_null_closes_are_dropped() {
    let s = server().await;
    serve(
        &s,
        "/v8/finance/chart/%5EVIX",
        r#"{"chart":{"result":[{"meta":{"symbol":"^VIX"},"timestamp":[1700000000,1700086400],
            "indicators":{"quote":[{"open":[1,2],"high":[1,2],"low":[1,2],"close":[null,2],"volume":[0,0]}]}}],"error":null}}"#,
    )
    .await;
    let res = client(&s)
        .await
        .chart_range("^VIX", &ChartParams::with_range("1mo", "1d"))
        .await
        .unwrap();
    assert_eq!(res.bars.len(), 1);
    assert_eq!((res.bars[0].close, res.bars[0].adj_close), (2.0, 2.0));
    // El símbolo se escapa en la ruta.
    let reqs = s.received_requests().await.unwrap();
    assert!(reqs.iter().any(|r| r.url.path() == "/v8/finance/chart/%5EVIX"));
}

#[tokio::test]
async fn invalid_params_fail_before_touching_the_network() {
    let s = server().await;
    let c = client(&s).await;
    let err = c.chart_range("AAPL", &ChartParams::default()).await.unwrap_err();
    assert!(matches!(err, Error::InvalidParams(_)), "{err}");
    let both = ChartParams {
        start: Some(Utc::now()),
        ..ChartParams::with_range("1y", "1d")
    };
    assert!(matches!(
        c.chart_range("AAPL", &both).await.unwrap_err(),
        Error::InvalidParams(_)
    ));
    assert!(s
        .received_requests()
        .await
        .unwrap()
        .iter()
        .all(|r| !r.url.path().contains("chart")));
}

#[tokio::test]
async fn daily_bars_are_adjusted_at_midnight_and_empty_is_not_found() {
    let s = server().await;
    serve(&s, "/v8/finance/chart/AAPL", CHART_JSON).await;
    serve(&s, "/v8/finance/chart/NADA", r#"{"chart":{"result":[{"meta":{"symbol":"NADA"},"timestamp":[],"indicators":{"quote":[{}]}}],"error":null}}"#).await;
    let c = client(&s).await;
    let start = Utc.with_ymd_and_hms(2023, 11, 1, 0, 0, 0).unwrap();
    let end = Utc.with_ymd_and_hms(2023, 12, 1, 0, 0, 0).unwrap();

    let bars = c.daily_bars("AAPL", start, end).await.unwrap();
    assert_eq!(bars.len(), 2);
    assert_eq!(bars[0].close, 0.75);
    assert_eq!((bars[0].time.hour(), bars[0].time.minute()), (0, 0));
    assert_eq!(bars[0].time.timezone(), Tz::America__New_York);

    let err = c.daily_bars("NADA", start, end).await.unwrap_err();
    assert!(err.is_not_found(), "{err}");
}
