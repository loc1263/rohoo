// Utilidades de los tests de integración: servidor Yahoo falso (wiremock), cliente de prueba y fixtures.
// Autor: Luis Oyanader C + Claude
// Fecha: 2026-12-17

#![allow(dead_code)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use rohoo::{Client, ClientBuilder};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

pub const CRUMB: &str = "test-crumb";

pub fn fixture(name: &str) -> String {
    let p = format!("{}/tests/testdata/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{p}: {e}"))
}

pub fn json_response(status: u16, body: impl Into<String>) -> ResponseTemplate {
    ResponseTemplate::new(status).set_body_raw(body.into(), "application/json")
}

pub async fn server() -> MockServer {
    let s = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/test/getcrumb"))
        .respond_with(ResponseTemplate::new(200).set_body_string(CRUMB))
        .mount(&s)
        .await;
    s
}

pub async fn serve(s: &MockServer, p: &str, body: impl Into<String>) {
    Mock::given(method("GET"))
        .and(path(p))
        .respond_with(json_response(200, body))
        .mount(s)
        .await;
}

pub fn builder(s: &MockServer) -> ClientBuilder {
    Client::builder()
        .base_url(s.uri())
        .consent_url(format!("{}/consent", s.uri()))
        .lazy_bootstrap()
}

pub async fn client(s: &MockServer) -> Client {
    builder(s).build().await.unwrap()
}

pub async fn client_recording_sleeps(
    s: &MockServer,
    b: ClientBuilder,
) -> (Client, Arc<Mutex<Vec<Duration>>>) {
    let sleeps = Arc::new(Mutex::new(Vec::new()));
    let rec = sleeps.clone();
    let c = b
        .base_url(s.uri())
        .consent_url(format!("{}/consent", s.uri()))
        .lazy_bootstrap()
        .sleeper(move |d| {
            rec.lock().unwrap().push(d);
            Box::pin(async {})
        })
        .build()
        .await
        .unwrap();
    (c, sleeps)
}

pub async fn hits(s: &MockServer, p: &str) -> usize {
    s.received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.url.path() == p)
        .count()
}

pub fn query_of(r: &wiremock::Request, key: &str) -> Option<String> {
    r.url
        .query_pairs()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.into_owned())
}
