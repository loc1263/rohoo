// Tests de sesión (crumb), reintentos, rate limits, limiter y hook de requests contra un servidor Yahoo falso.
// Autor: Luis Oyanader C + Claude
// Fecha: 2026-12-17

mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::*;
use rohoo::{ChartParams, Client, Error, IntervalLimiter, RateLimitPolicy, RetryPolicy};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const OK_CHART: &str = r#"{"chart":{"result":[{"meta":{"symbol":"AAPL"},"timestamp":[1700000000],
  "indicators":{"quote":[{"close":[1.5]}],"adjclose":[{"adjclose":[1.5]}]}}],"error":null}}"#;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

async fn chart(c: &Client) -> rohoo::Result<rohoo::ChartResult> {
    c.chart_range("AAPL", &ChartParams::with_range("1y", "1d")).await
}

/// `failures` respuestas con `status` y luego el chart correcto.
async fn flaky(s: &MockServer, status: u16, failures: u64) {
    Mock::given(method("GET"))
        .and(path("/v8/finance/chart/AAPL"))
        .respond_with(ResponseTemplate::new(status))
        .up_to_n_times(failures)
        .mount(s)
        .await;
    serve(s, "/v8/finance/chart/AAPL", OK_CHART).await;
}

#[tokio::test]
async fn bootstrap_fetches_cookie_url_and_crumb_eagerly() {
    let s = server().await;
    Mock::given(method("GET"))
        .and(path("/consent"))
        .respond_with(ResponseTemplate::new(404).insert_header("set-cookie", "A3=sesion; Path=/"))
        .mount(&s)
        .await;
    let c = Client::builder()
        .base_url(s.uri())
        .consent_url(format!("{}/consent", s.uri()))
        .build()
        .await
        .unwrap();
    assert_eq!(hits(&s, "/consent").await, 1);
    assert_eq!(hits(&s, "/v1/test/getcrumb").await, 1);

    // La cookie fijada por la visita de consentimiento viaja en el siguiente request.
    c.get_json("/x", &[]).await.ok();
    let reqs = s.received_requests().await.unwrap();
    let crumb_req = reqs.iter().find(|r| r.url.path() == "/v1/test/getcrumb").unwrap();
    assert!(crumb_req
        .headers
        .get("cookie")
        .is_some_and(|v| v.to_str().unwrap().contains("A3=sesion")));
}

#[tokio::test]
async fn invalid_crumb_response_fails_the_build() {
    let s = MockServer::start().await;
    serve(&s, "/v1/test/getcrumb", "<html>nope</html>").await;
    let err = Client::builder()
        .base_url(s.uri())
        .consent_url(format!("{}/consent", s.uri()))
        .build()
        .await
        .unwrap_err();
    assert!(err.to_string().contains("respuesta de crumb inválida"), "{err}");
}

#[tokio::test]
async fn invalid_base_url_is_rejected() {
    for bad in ["", "no-es-url", "http://"] {
        let err = Client::builder()
            .base_url(bad)
            .lazy_bootstrap()
            .build()
            .await
            .unwrap_err();
        assert!(matches!(err, Error::InvalidParams(_)), "{bad:?}: {err}");
    }
}

#[tokio::test]
async fn chart_never_needs_the_session() {
    let s = MockServer::start().await; // sin getcrumb
    serve(&s, "/v8/finance/chart/AAPL", OK_CHART).await;
    chart(&client(&s).await).await.unwrap();
    assert_eq!(hits(&s, "/v1/test/getcrumb").await, 0);
}

#[tokio::test]
async fn concurrent_lazy_calls_share_one_bootstrap() {
    let s = server().await;
    serve(
        &s,
        "/v7/finance/quote",
        r#"{"quoteResponse":{"result":[],"error":null}}"#,
    )
    .await;
    let c = client(&s).await;
    let calls = (0..8).map(|_| c.quotes(&["AAPL"]));
    for r in futures_util::future::join_all(calls).await {
        r.unwrap();
    }
    assert_eq!(hits(&s, "/v1/test/getcrumb").await, 1);
}

#[tokio::test]
async fn transient_failures_are_retried_with_exponential_backoff() {
    let s = server().await;
    flaky(&s, 503, 2).await;
    let (c, sleeps) = client_recording_sleeps(&s, Client::builder()).await;
    chart(&c).await.unwrap();
    assert_eq!(hits(&s, "/v8/finance/chart/AAPL").await, 3);
    assert_eq!(*sleeps.lock().unwrap(), vec![ms(200), ms(400)]);
}

#[tokio::test]
async fn attempts_are_exhausted_and_the_last_error_is_kept() {
    let s = server().await;
    Mock::given(method("GET"))
        .and(path("/v8/finance/chart/AAPL"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&s)
        .await;
    let (c, sleeps) = client_recording_sleeps(&s, Client::builder()).await;
    let err = chart(&c).await.unwrap_err();
    assert!(matches!(err, Error::Exhausted { attempts: 4, .. }), "{err}");
    assert!(err.to_string().contains("agotados 4 intentos"));
    assert_eq!(err.status().unwrap().status_code, 500);
    assert_eq!(hits(&s, "/v8/finance/chart/AAPL").await, 4);
    assert_eq!(sleeps.lock().unwrap().len(), 3);
}

#[tokio::test]
async fn non_retryable_statuses_return_immediately() {
    let s = server().await;
    Mock::given(method("GET"))
        .and(path("/v8/finance/chart/AAPL"))
        .respond_with(ResponseTemplate::new(400).set_body_string("mala"))
        .mount(&s)
        .await;
    let (c, sleeps) = client_recording_sleeps(&s, Client::builder()).await;
    let err = chart(&c).await.unwrap_err();
    let st = err.status().unwrap();
    assert_eq!((st.status_code, st.body.as_str()), (400, "mala"));
    assert_eq!(hits(&s, "/v8/finance/chart/AAPL").await, 1);
    assert!(sleeps.lock().unwrap().is_empty());
}

#[tokio::test]
async fn network_errors_are_retried() {
    // Un puerto recién liberado: nadie escucha y la conexión es rechazada.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let uri = format!("http://127.0.0.1:{port}");
    let c = Client::builder()
        .base_url(uri)
        .lazy_bootstrap()
        .retry_policy(RetryPolicy {
            max_attempts: 2,
            ..Default::default()
        })
        .sleeper(|_| Box::pin(async {}))
        .build()
        .await
        .unwrap();
    let err = chart(&c).await.unwrap_err();
    assert!(
        matches!(err, Error::Exhausted { attempts: 2, ref source } if matches!(**source, Error::Network(_))),
        "{err}"
    );
}

#[tokio::test]
async fn http_401_renews_the_crumb_and_retries_with_the_new_one() {
    let s = MockServer::start().await;
    let crumbs = Arc::new(AtomicUsize::new(0));
    let n = crumbs.clone();
    Mock::given(method("GET"))
        .and(path("/v1/test/getcrumb"))
        .respond_with(move |_: &wiremock::Request| {
            ResponseTemplate::new(200)
                .set_body_string(format!("crumb{}", n.fetch_add(1, Ordering::SeqCst) + 1))
        })
        .mount(&s)
        .await;
    Mock::given(method("GET"))
        .and(path("/v7/finance/quote"))
        .respond_with(|r: &wiremock::Request| {
            if query_of(r, "crumb").as_deref() == Some("crumb2") {
                json_response(
                    200,
                    r#"{"quoteResponse":{"result":[{"symbol":"AAPL"}],"error":null}}"#,
                )
            } else {
                ResponseTemplate::new(401)
            }
        })
        .mount(&s)
        .await;
    let (c, _) = client_recording_sleeps(&s, Client::builder()).await;
    let qs = c.quotes(&["AAPL"]).await.unwrap();
    assert_eq!(qs[0].symbol, "AAPL");
    assert_eq!(crumbs.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn persistent_401_is_unauthorized() {
    let s = server().await;
    Mock::given(method("GET"))
        .and(path("/v7/finance/quote"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&s)
        .await;
    let (c, _) = client_recording_sleeps(
        &s,
        Client::builder().retry_policy(RetryPolicy {
            max_attempts: 2,
            ..Default::default()
        }),
    )
    .await;
    let err = c.quotes(&["AAPL"]).await.unwrap_err();
    assert!(err.is_unauthorized(), "{err}");
}

#[tokio::test]
async fn rate_limit_without_retry_returns_at_once() {
    let s = server().await;
    Mock::given(method("GET"))
        .and(path("/v8/finance/chart/AAPL"))
        .respond_with(ResponseTemplate::new(429))
        .mount(&s)
        .await;
    let policy = RetryPolicy {
        retry_rate_limit: false,
        ..Default::default()
    };
    let (c, sleeps) = client_recording_sleeps(&s, Client::builder().retry_policy(policy)).await;
    let err = chart(&c).await.unwrap_err();
    assert!(
        err.is_rate_limit() && !matches!(err, Error::Exhausted { .. }),
        "{err}"
    );
    assert_eq!(hits(&s, "/v8/finance/chart/AAPL").await, 1);
    assert!(sleeps.lock().unwrap().is_empty());
}

#[tokio::test]
async fn rate_limits_have_their_own_budget_and_honor_retry_after() {
    let s = server().await;
    Mock::given(method("GET"))
        .and(path("/v8/finance/chart/AAPL"))
        .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "7"))
        .up_to_n_times(3)
        .mount(&s)
        .await;
    serve(&s, "/v8/finance/chart/AAPL", OK_CHART).await;
    let policy = RetryPolicy {
        max_attempts: 1, // los 429 no consumen max_attempts
        rate_limit: Some(RateLimitPolicy {
            max_retries: 5,
            base_delay: Duration::from_secs(1),
            max_delay: Duration::from_secs(4),
            honor_retry_after: false,
            ..Default::default()
        }),
        ..Default::default()
    };
    let (c, sleeps) = client_recording_sleeps(&s, Client::builder().retry_policy(policy)).await;
    chart(&c).await.unwrap();
    assert_eq!(
        *sleeps.lock().unwrap(),
        vec![
            Duration::from_secs(1),
            Duration::from_secs(2),
            Duration::from_secs(4)
        ]
    );

    let s = server().await;
    Mock::given(method("GET"))
        .and(path("/v8/finance/chart/AAPL"))
        .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "7"))
        .up_to_n_times(1)
        .mount(&s)
        .await;
    serve(&s, "/v8/finance/chart/AAPL", OK_CHART).await;
    let rl = RateLimitPolicy {
        max_retries: 1,
        base_delay: Duration::from_secs(1),
        honor_retry_after: true,
        ..Default::default()
    };
    let (c, sleeps) = client_recording_sleeps(
        &s,
        Client::builder().retry_policy(RetryPolicy {
            rate_limit: Some(rl),
            ..Default::default()
        }),
    )
    .await;
    chart(&c).await.unwrap();
    assert_eq!(*sleeps.lock().unwrap(), vec![Duration::from_secs(7)]);
}

#[tokio::test]
async fn rate_limit_budget_exhaustion_is_classified() {
    let s = server().await;
    Mock::given(method("GET"))
        .and(path("/v8/finance/chart/AAPL"))
        .respond_with(ResponseTemplate::new(429))
        .mount(&s)
        .await;
    let rl = RateLimitPolicy {
        max_retries: 2,
        base_delay: ms(10),
        ..Default::default()
    };
    let (c, _) = client_recording_sleeps(
        &s,
        Client::builder().retry_policy(RetryPolicy {
            rate_limit: Some(rl),
            ..Default::default()
        }),
    )
    .await;
    let err = chart(&c).await.unwrap_err();
    assert!(
        matches!(err, Error::RateLimitExhausted { retries: 2, .. }) && err.is_rate_limit(),
        "{err}"
    );
    assert_eq!(hits(&s, "/v8/finance/chart/AAPL").await, 3);
}

#[tokio::test]
async fn too_many_requests_in_a_200_body_uses_the_rate_limit_budget() {
    let s = server().await;
    Mock::given(method("GET"))
        .and(path("/v8/finance/chart/AAPL"))
        .respond_with(json_response(200, fixture("chart_too_many.json")))
        .up_to_n_times(2)
        .mount(&s)
        .await;
    serve(&s, "/v8/finance/chart/AAPL", OK_CHART).await;
    let rl = RateLimitPolicy {
        max_retries: 3,
        base_delay: ms(10),
        ..Default::default()
    };
    let (c, sleeps) = client_recording_sleeps(
        &s,
        Client::builder().retry_policy(RetryPolicy {
            rate_limit: Some(rl),
            ..Default::default()
        }),
    )
    .await;
    chart(&c).await.unwrap();
    assert_eq!(*sleeps.lock().unwrap(), vec![ms(10), ms(20)]);

    // Sin RateLimit, el cuerpo 200 se devuelve como error clasificado, sin reintentos.
    let s = server().await;
    serve(&s, "/v8/finance/chart/AAPL", fixture("chart_too_many.json")).await;
    let err = chart(&client(&s).await).await.unwrap_err();
    assert!(err.is_rate_limit());
    assert_eq!(hits(&s, "/v8/finance/chart/AAPL").await, 1);
}

#[tokio::test]
async fn on_retry_sees_each_failure_and_delay() {
    let s = server().await;
    flaky(&s, 502, 2).await;
    let seen: Arc<Mutex<Vec<(u32, u16, Duration)>>> = Arc::default();
    let rec = seen.clone();
    let policy = RetryPolicy {
        on_retry: Some(Arc::new(move |n, e, d| {
            rec.lock().unwrap().push((n, e.status().unwrap().status_code, d))
        })),
        ..Default::default()
    };
    let (c, _) = client_recording_sleeps(&s, Client::builder().retry_policy(policy)).await;
    chart(&c).await.unwrap();
    assert_eq!(*seen.lock().unwrap(), vec![(1, 502, ms(200)), (2, 502, ms(400))]);
}

#[tokio::test]
async fn with_retry_policy_overrides_per_call_and_shares_the_session() {
    let s = server().await;
    Mock::given(method("GET"))
        .and(path("/v8/finance/chart/AAPL"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&s)
        .await;
    let (c, _) = client_recording_sleeps(&s, Client::builder()).await;
    let once = c.with_retry_policy(RetryPolicy {
        max_attempts: 1,
        ..Default::default()
    });
    assert!(chart(&once).await.is_err());
    assert_eq!(hits(&s, "/v8/finance/chart/AAPL").await, 1);
    assert!(chart(&c).await.is_err());
    assert_eq!(
        hits(&s, "/v8/finance/chart/AAPL").await,
        5,
        "el cliente original conserva su política"
    );
}

#[tokio::test]
async fn limiter_waits_before_every_request_including_retries_and_bootstrap() {
    let s = server().await;
    flaky(&s, 503, 1).await;
    let waits = Arc::new(AtomicUsize::new(0));
    let w = waits.clone();
    let c = Client::builder()
        .base_url(s.uri())
        .consent_url(format!("{}/consent", s.uri()))
        .sleeper(|_| Box::pin(async {}))
        .limiter(move || {
            w.fetch_add(1, Ordering::SeqCst);
            async { Ok(()) }
        })
        .build()
        .await
        .unwrap();
    assert_eq!(waits.load(Ordering::SeqCst), 2, "consentimiento + getcrumb");
    chart(&c).await.unwrap();
    assert_eq!(waits.load(Ordering::SeqCst), 4, "un intento fallido y uno bueno");
}

#[tokio::test]
async fn limiter_error_ends_the_call_without_retrying() {
    let s = server().await;
    serve(&s, "/v8/finance/chart/AAPL", OK_CHART).await;
    let c = builder(&s)
        .limiter(|| async { Err::<(), rohoo::BoxError>("cupo agotado".into()) })
        .build()
        .await
        .unwrap();
    let err = chart(&c).await.unwrap_err();
    assert!(
        matches!(err, Error::Limiter(_)) && err.to_string().contains("cupo agotado"),
        "{err}"
    );
    assert_eq!(hits(&s, "/v8/finance/chart/AAPL").await, 0);
}

#[tokio::test]
async fn interval_limiter_spaces_real_requests() {
    let s = server().await;
    serve(&s, "/v8/finance/chart/AAPL", OK_CHART).await;
    let c = builder(&s)
        .limiter(IntervalLimiter::new(ms(60)))
        .build()
        .await
        .unwrap();
    let t0 = std::time::Instant::now();
    for _ in 0..3 {
        chart(&c).await.unwrap();
    }
    assert!(t0.elapsed() >= ms(120), "{:?}", t0.elapsed());
}

#[tokio::test]
async fn request_hook_sees_every_request_without_the_crumb() {
    let s = server().await;
    flaky(&s, 503, 1).await;
    serve(
        &s,
        "/v7/finance/quote",
        r#"{"quoteResponse":{"result":[],"error":null}}"#,
    )
    .await;
    #[derive(Debug)]
    struct Seen {
        endpoint: &'static str,
        symbol: String,
        url: String,
        attempt: u32,
        status: u16,
        failed: bool,
    }
    let seen: Arc<Mutex<Vec<Seen>>> = Arc::default();
    let rec = seen.clone();
    let (c, _) = client_recording_sleeps(
        &s,
        Client::builder().request_hook(move |e| {
            rec.lock().unwrap().push(Seen {
                endpoint: e.endpoint,
                symbol: e.symbol.clone(),
                url: e.url.clone(),
                attempt: e.attempt,
                status: e.status_code,
                failed: e.error.is_some(),
            })
        }),
    )
    .await;
    chart(&c).await.unwrap();
    c.quotes(&["AAPL", "MSFT"]).await.unwrap();

    let seen = seen.lock().unwrap();
    let got: Vec<_> = seen
        .iter()
        .map(|e| (e.endpoint, e.symbol.as_str(), e.attempt, e.status, e.failed))
        .collect();
    assert_eq!(
        got,
        vec![
            ("chart", "AAPL", 1, 503, true),
            ("chart", "AAPL", 2, 200, false),
            ("consent", "", 1, 404, true),
            ("getcrumb", "", 1, 200, false),
            ("quote", "AAPL,MSFT", 1, 200, false),
        ]
    );
    assert!(seen.iter().all(|e| !e.url.contains("crumb=")), "{seen:?}");
}

#[tokio::test]
async fn get_json_and_post_json_add_the_crumb_and_merge_queries() {
    let s = server().await;
    Mock::given(method("GET"))
        .and(path("/v1/algo"))
        .respond_with(json_response(200, r#"{"ok":1}"#))
        .mount(&s)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/otro"))
        .respond_with(json_response(200, r#"{"posted":true}"#))
        .mount(&s)
        .await;
    let c = client(&s).await;

    let body = c
        .get_json("v1/algo?a=1&crumb=viejo&b=x", &[("b", "y"), ("crumb", "falso")])
        .await
        .unwrap();
    assert_eq!(body, br#"{"ok":1}"#);
    let out = c
        .post_json("/v1/otro", &[("k", "v")], Some(&serde_json::json!({"n": 1})))
        .await
        .unwrap();
    assert_eq!(out, br#"{"posted":true}"#);
    c.post_json::<()>("/v1/otro", &[], None).await.unwrap();

    let reqs = s.received_requests().await.unwrap();
    let get = reqs.iter().find(|r| r.url.path() == "/v1/algo").unwrap();
    let pairs: Vec<_> = get
        .url
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    assert!(pairs.contains(&("a".into(), "1".into())) && pairs.contains(&("b".into(), "y".into())));
    assert_eq!(
        pairs.iter().filter(|(k, _)| k == "crumb").collect::<Vec<_>>(),
        vec![&("crumb".to_string(), CRUMB.to_string())]
    );
    assert!(!pairs.contains(&("b".into(), "x".into())));

    let posts: Vec<_> = reqs.iter().filter(|r| r.method.as_str() == "POST").collect();
    assert_eq!(posts[0].headers.get("content-type").unwrap(), "application/json");
    assert_eq!(posts[0].body, br#"{"n":1}"#);
    assert_eq!(query_of(posts[0], "k").as_deref(), Some("v"));
    assert!(posts[1].body.is_empty());
}

#[tokio::test]
async fn get_json_accepts_absolute_urls_and_rejects_bad_paths() {
    let s = server().await;
    serve(&s, "/abs", "{}").await;
    let c = client(&s).await;
    c.get_json(&format!("{}/abs", s.uri()), &[]).await.unwrap();
    assert!(matches!(
        c.get_json("http://", &[]).await.unwrap_err(),
        Error::InvalidParams(_)
    ));
}

#[tokio::test]
async fn non_200_responses_are_status_errors_with_a_truncated_body() {
    let s = server().await;
    Mock::given(method("GET"))
        .and(path("/x"))
        .respond_with(ResponseTemplate::new(404).set_body_string("n".repeat(1000)))
        .mount(&s)
        .await;
    let err = client(&s).await.get_json("/x", &[]).await.unwrap_err();
    let st = err.status().unwrap();
    assert_eq!((st.status_code, st.body.len()), (404, 300));
    assert!(err.is_not_found());
    assert!(st.url.contains("/x"));
}
