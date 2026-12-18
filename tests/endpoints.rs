// Tests de quotes, info, fundamentals-timeseries y screener contra un servidor Yahoo falso, con respuestas grabadas.
// Autor: Luis Oyanader C + Claude
// Fecha: 2026-12-17

mod common;

use chrono_tz::Tz;
use common::*;
use rohoo::screener::{and, eq, gte, is_in};
use rohoo::{timeseries_points, Client, Error, InfoOptions, Query, ScreenParams, QUOTE_BATCH_SIZE};
use serde_json::{json, Value};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

async fn client_no_retry_sleep(s: &MockServer) -> Client {
    builder(s).sleeper(|_| Box::pin(async {})).build().await.unwrap()
}

// ---- quotes ----

#[tokio::test]
async fn quotes_parses_the_mixed_fixture() {
    let s = server().await;
    serve(&s, "/v7/finance/quote", fixture("quote_mixed.json")).await;
    let qs = client(&s)
        .await
        .quotes(&["AAPL", "SQM-B.SN", "CLP=X", "^VIX", "BTC-USD", "SPY"])
        .await
        .unwrap();
    assert_eq!(qs.len(), 6);

    let aapl = &qs[0];
    assert_eq!(
        (
            aapl.symbol.as_str(),
            aapl.quote_type.as_str(),
            aapl.currency.as_str()
        ),
        ("AAPL", "EQUITY", "USD")
    );
    assert_eq!(aapl.price, 339.645);
    assert_eq!(aapl.market_cap, 4_956_840_001_536.0);
    assert_eq!(aapl.time.unwrap().timezone(), Tz::America__New_York);
    assert_eq!(aapl.time.unwrap().timestamp(), 1_791_827_265);
    assert!(aapl.shares() > 0.0);

    let fx = qs.iter().find(|q| q.symbol == "CLP=X").unwrap();
    assert_eq!((fx.quote_type.as_str(), fx.market_cap), ("CURRENCY", 0.0));
    assert_eq!(qs[4].time.unwrap().timezone(), Tz::UTC);
    assert!(qs[0].raw.contains_key("regularMarketPrice"));

    let reqs = s.received_requests().await.unwrap();
    let r = reqs.iter().find(|r| r.url.path() == "/v7/finance/quote").unwrap();
    assert_eq!(
        query_of(r, "symbols").as_deref(),
        Some("AAPL,SQM-B.SN,CLP=X,^VIX,BTC-USD,SPY")
    );
    assert_eq!(query_of(r, "formatted").as_deref(), Some("false"));
    assert_eq!(query_of(r, "crumb").as_deref(), Some(CRUMB));
}

#[tokio::test]
async fn quotes_dedups_batches_and_keeps_partial_results() {
    let s = server().await;
    let n = QUOTE_BATCH_SIZE + 5;
    let symbols: Vec<String> = (0..n).map(|i| format!("S{i}")).collect();
    // Primer lote bien; el segundo falla con un 400 que trae el detalle en el cuerpo.
    Mock::given(method("GET"))
        .and(path("/v7/finance/quote"))
        .and(wiremock::matchers::query_param(
            "symbols",
            symbols[..QUOTE_BATCH_SIZE].join(","),
        ))
        .respond_with(json_response(
            200,
            r#"{"quoteResponse":{"result":[{"symbol":"S0"}],"error":null}}"#,
        ))
        .mount(&s)
        .await;
    Mock::given(method("GET"))
        .and(path("/v7/finance/quote"))
        .respond_with(json_response(400, fixture("quote_bad_request.json")))
        .mount(&s)
        .await;
    let c = client_no_retry_sleep(&s).await;

    let mut input: Vec<&str> = symbols.iter().map(String::as_str).collect();
    input.extend(["", "  ", "S0", " S1"]); // vacíos y repetidos se descartan
    let (got, err) = c.quotes_partial(&input).await;
    assert_eq!(got.iter().map(|q| q.symbol.as_str()).collect::<Vec<_>>(), ["S0"]);
    let err = err.unwrap();
    assert!(
        matches!(err, Error::Context { .. }) && err.to_string().contains("Missing required query parameter"),
        "{err}"
    );
    assert_eq!(err.status().unwrap().status_code, 400);
    assert_eq!(hits(&s, "/v7/finance/quote").await, 2);
    assert!(c.quotes(&input).await.is_err());
}

#[tokio::test]
async fn quotes_empty_results_and_inputs() {
    let s = server().await;
    serve(&s, "/v7/finance/quote", fixture("quote_empty.json")).await;
    let c = client(&s).await;
    assert!(c.quotes(&["NOEXISTE"]).await.unwrap().is_empty());
    assert!(c.quotes::<&str>(&[]).await.unwrap().is_empty());
    assert_eq!(
        hits(&s, "/v7/finance/quote").await,
        1,
        "sin símbolos no hay request"
    );
}

#[tokio::test]
async fn quotes_error_in_a_200_body() {
    let s = server().await;
    serve(
        &s,
        "/v7/finance/quote",
        r#"{"quoteResponse":{"result":null,"error":{"code":"Not Found","description":"x"}}}"#,
    )
    .await;
    assert!(client(&s).await.quotes(&["A"]).await.unwrap_err().is_not_found());
    let s = server().await;
    serve(&s, "/v7/finance/quote", "{ no json").await;
    assert!(matches!(
        client(&s).await.quotes(&["A"]).await.unwrap_err(),
        Error::Parse(_)
    ));
}

// ---- info / quoteSummary ----

#[tokio::test]
async fn info_flattens_quote_summary_with_the_default_modules() {
    let s = server().await;
    serve(
        &s,
        "/v10/finance/quoteSummary/COPEC.SN",
        fixture("quotesummary_copec_sn.json"),
    )
    .await;
    let c = client(&s).await;
    let info = c.info("COPEC.SN", &InfoOptions::default()).await.unwrap();

    // summaryDetail va primero: el forwardPE corrupto de defaultKeyStatistics no gana.
    assert_eq!(info["forwardPE"], json!(11.162578));
    assert_eq!(info["dividendYield"], json!(0.0279));
    assert_eq!(info["symbol"], json!("COPEC.SN"));
    assert_eq!(info["sharesOutstanding"], json!(1_299_853_848));
    assert!(!info.contains_key("yield"), "los objetos vacíos se omiten");
    assert_eq!(rohoo::shares_outstanding(&info), 1_299_853_848.0);

    let reqs = s.received_requests().await.unwrap();
    let r = reqs
        .iter()
        .find(|r| r.url.path().contains("quoteSummary"))
        .unwrap();
    assert_eq!(
        query_of(r, "modules").as_deref(),
        Some("summaryDetail,price,defaultKeyStatistics,financialData,assetProfile,quoteType")
    );
    assert_eq!(query_of(r, "crumb").as_deref(), Some(CRUMB));

    let pct = c
        .info("COPEC.SN", &InfoOptions::default().percent_yield())
        .await
        .unwrap();
    assert!((pct["dividendYield"].as_f64().unwrap() - 2.79).abs() < 1e-9);
}

#[tokio::test]
async fn info_percent_yield_falls_back_to_yield_for_etfs() {
    let s = server().await;
    serve(
        &s,
        "/v10/finance/quoteSummary/SPY",
        fixture("quotesummary_spy.json"),
    )
    .await;
    let info = client(&s)
        .await
        .info("SPY", &InfoOptions::default().percent_yield())
        .await
        .unwrap();
    assert!((info["dividendYield"].as_f64().unwrap() - 0.99).abs() < 1e-9);
    assert_eq!(info["longName"], json!("State Street SPDR S&P 500 ETF Trust"));
}

#[tokio::test]
async fn info_trailing_peg_is_added_and_its_failure_is_ignored() {
    let s = server().await;
    serve(
        &s,
        "/v10/finance/quoteSummary/SPY",
        fixture("quotesummary_spy.json"),
    )
    .await;
    Mock::given(method("GET"))
        .and(path("/ws/fundamentals-timeseries/v1/finance/timeseries/SPY"))
        .respond_with(json_response(
            200,
            r#"{"timeseries":{"result":[{"trailingPegRatio":[
                {"asOfDate":"2026-01-01","periodType":"TTM","reportedValue":{"raw":1.5}},
                {"asOfDate":"2026-06-01","periodType":"TTM","reportedValue":{"raw":2.25}}]}],"error":null}}"#,
        ))
        .mount(&s)
        .await;
    let c = client(&s).await;
    let info = c
        .info("SPY", &InfoOptions::default().trailing_peg())
        .await
        .unwrap();
    assert_eq!(info["trailingPegRatio"], json!(2.25));

    let s = server().await;
    serve(
        &s,
        "/v10/finance/quoteSummary/SPY",
        fixture("quotesummary_spy.json"),
    )
    .await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(400))
        .mount(&s)
        .await;
    serve(
        &s,
        "/v10/finance/quoteSummary/SPY",
        fixture("quotesummary_spy.json"),
    )
    .await;
    let info = client(&s)
        .await
        .info("SPY", &InfoOptions::default().trailing_peg())
        .await
        .unwrap();
    assert!(!info.contains_key("trailingPegRatio"));
}

#[tokio::test]
async fn quote_summary_errors_are_classified() {
    let s = server().await;
    serve(&s, "/v10/finance/quoteSummary/ZZZ", r#"{"quoteSummary":{"result":null,"error":{"code":"Not Found","description":"Quote not found for ticker symbol: ZZZ"}}}"#).await;
    serve(
        &s,
        "/v10/finance/quoteSummary/RL",
        r#"{"quoteSummary":{"result":null,"error":{"code":"Too Many Requests","description":"slow down"}}}"#,
    )
    .await;
    serve(
        &s,
        "/v10/finance/quoteSummary/EMPTY",
        r#"{"quoteSummary":{"result":[],"error":null}}"#,
    )
    .await;
    let c = client(&s).await;
    assert!(c
        .quote_summary("ZZZ", &["price"])
        .await
        .unwrap_err()
        .is_not_found());
    assert!(c
        .quote_summary("RL", &["price"])
        .await
        .unwrap_err()
        .is_rate_limit());
    assert!(c.quote_summary("EMPTY", &["price"]).await.unwrap().is_empty());
}

// ---- fundamentals-timeseries ----

#[tokio::test]
async fn fundamentals_timeseries_parses_the_recorded_response() {
    let s = server().await;
    serve(
        &s,
        "/ws/fundamentals-timeseries/v1/finance/timeseries/AAPL",
        fixture("timeseries_aapl.json"),
    )
    .await;
    let data = client(&s)
        .await
        .fundamentals_timeseries("AAPL", &["quarterlyCapitalExpenditure", "x"])
        .await
        .unwrap();
    let pts = timeseries_points(&data, "quarterlyCapitalExpenditure");
    assert!(pts.len() >= 4);
    assert!(
        pts.windows(2).all(|w| w[0].date >= w[1].date),
        "la más reciente primero"
    );
    assert_eq!(
        (pts[0].period_type.as_str(), pts[0].currency.as_str()),
        ("3M", "USD")
    );
    assert!(pts[0].value < 0.0);

    let reqs = s.received_requests().await.unwrap();
    let r = reqs.iter().find(|r| r.url.path().contains("timeseries")).unwrap();
    assert_eq!(query_of(r, "symbol").as_deref(), Some("AAPL"));
    assert_eq!(
        query_of(r, "type").as_deref(),
        Some("quarterlyCapitalExpenditure,x")
    );
    let (p1, p2) = (
        query_of(r, "period1").unwrap().parse::<i64>().unwrap(),
        query_of(r, "period2").unwrap().parse::<i64>().unwrap(),
    );
    assert!(
        ((p2 - p1) as f64 / 86_400.0 / 365.25 - 6.0).abs() < 0.05,
        "seis años de historia"
    );
}

#[tokio::test]
async fn trailing_peg_returns_none_without_data() {
    let s = server().await;
    serve(
        &s,
        "/ws/fundamentals-timeseries/v1/finance/timeseries/X",
        r#"{"timeseries":{"result":[{"meta":{}}],"error":null}}"#,
    )
    .await;
    assert_eq!(client(&s).await.trailing_peg("X").await.unwrap(), None);
}

// ---- screener ----

#[tokio::test]
async fn screen_posts_the_query_and_parses_the_page() {
    let s = server().await;
    Mock::given(method("POST"))
        .and(path("/v1/finance/screener"))
        .respond_with(json_response(200, fixture("screener_us_megacap.json")))
        .mount(&s)
        .await;
    let res = client(&s)
        .await
        .screen(&ScreenParams {
            query: and([eq("region", "us"), gte("intradaymarketcap", 200e9)]),
            size: 2,
            sort_field: "intradaymarketcap".into(),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(
        (res.start, res.count, res.total, res.quotes.len()),
        (0, 2, 122, 2)
    );
    assert_eq!(
        (res.quotes[0].symbol.as_str(), res.quotes[0].region.as_str()),
        ("NVDA", "US")
    );
    assert_eq!(res.quotes[0].market_cap, 5_466_880_475_136.0);

    let reqs = s.received_requests().await.unwrap();
    let r = reqs.iter().find(|r| r.method.as_str() == "POST").unwrap();
    assert_eq!(query_of(r, "formatted").as_deref(), Some("false"));
    assert_eq!(query_of(r, "crumb").as_deref(), Some(CRUMB));
    let body: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(body["size"], 2);
    assert_eq!(body["sortField"], "intradaymarketcap");
    assert_eq!(body["sortType"], "DESC");
    assert_eq!(body["quoteType"], "EQUITY");
    assert_eq!(body["offset"], 0);
    assert_eq!(body["query"]["operator"], "AND");
    assert_eq!(
        body["query"]["operands"][1],
        json!({"operator": "GTE", "operands": ["intradaymarketcap", 200e9]})
    );
}

#[tokio::test]
async fn screen_defaults_and_ascending_sort() {
    let s = server().await;
    Mock::given(method("POST"))
        .and(path("/v1/finance/screener"))
        .respond_with(json_response(200, fixture("screener_empty.json")))
        .mount(&s)
        .await;
    let res = client(&s)
        .await
        .screen(&ScreenParams {
            query: is_in("exchange", ["NMS", "NYQ"]),
            sort_asc: true,
            offset: 10,
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(
        (res.total, res.count, res.quotes.len()),
        (0, 0, 0),
        "sin coincidencias no es un error"
    );
    let reqs = s.received_requests().await.unwrap();
    let body: Value =
        serde_json::from_slice(&reqs.iter().find(|r| r.method.as_str() == "POST").unwrap().body).unwrap();
    assert_eq!(
        (
            body["size"].clone(),
            body["sortField"].clone(),
            body["sortType"].clone()
        ),
        (json!(25), json!("ticker"), json!("ASC"))
    );
    assert_eq!(body["offset"], 10);
}

#[tokio::test]
async fn screen_validates_before_the_network() {
    let s = server().await;
    let c = client(&s).await;
    let e = c.screen(&ScreenParams::default()).await.unwrap_err();
    assert!(matches!(e, Error::InvalidParams(_)), "{e}");
    let too_big = ScreenParams {
        query: eq("a", 1),
        size: 251,
        ..Default::default()
    };
    assert!(matches!(
        c.screen(&too_big).await.unwrap_err(),
        Error::InvalidParams(_)
    ));
    let nested_empty = ScreenParams {
        query: and([Query::default(), eq("a", 1)]),
        ..Default::default()
    };
    assert!(matches!(
        c.screen(&nested_empty).await.unwrap_err(),
        Error::InvalidParams(_)
    ));
    assert!(matches!(
        c.screen_predefined(" ", 0, 0).await.unwrap_err(),
        Error::InvalidParams(_)
    ));
    assert!(matches!(
        c.screen_predefined("x", 0, 999).await.unwrap_err(),
        Error::InvalidParams(_)
    ));
    assert_eq!(hits(&s, "/v1/finance/screener").await, 0);
}

#[tokio::test]
async fn screen_bad_operator_returns_yahoos_message() {
    let s = server().await;
    Mock::given(method("POST"))
        .and(path("/v1/finance/screener"))
        .respond_with(json_response(400, fixture("screener_bad_operator.json")))
        .mount(&s)
        .await;
    let err = client(&s)
        .await
        .screen(&ScreenParams {
            query: eq("a", 1),
            ..Default::default()
        })
        .await
        .unwrap_err();
    assert!(err.to_string().contains("Unsupported operator: FOO"), "{err}");
    assert_eq!(err.status().unwrap().status_code, 400);
}

#[tokio::test]
async fn screen_predefined_parses_and_classifies() {
    let s = server().await;
    Mock::given(method("GET"))
        .and(path("/v1/finance/screener/predefined/saved"))
        .and(wiremock::matchers::query_param("scrIds", "day_gainers"))
        .respond_with(json_response(
            200,
            fixture("screener_predefined_day_gainers.json"),
        ))
        .mount(&s)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/finance/screener/predefined/saved"))
        .respond_with(json_response(404, fixture("screener_predefined_not_found.json")))
        .mount(&s)
        .await;
    let c = client(&s).await;
    let res = c.screen_predefined("day_gainers", 5, 2).await.unwrap();
    assert_eq!(
        (res.count, res.total, res.quotes[0].symbol.as_str()),
        (2, 45, "FIGS")
    );
    let reqs = s.received_requests().await.unwrap();
    let r = reqs.iter().find(|r| r.url.path().contains("predefined")).unwrap();
    assert_eq!(
        (query_of(r, "count").as_deref(), query_of(r, "offset").as_deref()),
        (Some("2"), Some("5"))
    );

    let err = c.screen_predefined("no_existe", 0, 0).await.unwrap_err();
    assert!(err.is_not_found(), "{err}");
    assert_eq!(err.status().unwrap().status_code, 404);
}

#[tokio::test]
async fn screen_without_result_block_is_empty_screen() {
    let s = server().await;
    serve(
        &s,
        "/v1/finance/screener/predefined/saved",
        r#"{"finance":{"result":[],"error":null}}"#,
    )
    .await;
    let err = client(&s).await.screen_predefined("x", 0, 0).await.unwrap_err();
    assert!(matches!(err, Error::EmptyScreen(_)), "{err}");
}
