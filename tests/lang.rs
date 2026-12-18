// Verifica que los mensajes de error y las señales cambian con el idioma elegido en el cliente.
// Autor: Luis Oyanader C + Claude
// Fecha: 2026-12-18

mod common;

use common::*;
use rohoo::{BbSignal, ChartParams, Client, Cross, Error, Lang, RsiSignal};
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

#[tokio::test]
async fn english_is_the_default_language() {
    let s = server().await;
    assert_eq!(client(&s).await.lang(), Lang::En);
    assert_eq!(builder(&s).lang(Lang::Ja).build().await.unwrap().lang(), Lang::Ja);
}

#[tokio::test]
async fn exhausted_attempts_are_reported_in_the_client_language() {
    let expected = [
        (Lang::En, "all 4 attempts failed"),
        (Lang::Es, "agotados 4 intentos"),
        (Lang::Zh, "已用尽 4 次尝试"),
        (Lang::Ja, "4 回の試行をすべて使い果たしました"),
    ];
    for (lang, text) in expected {
        let s = server().await;
        Mock::given(method("GET"))
            .and(path("/v8/finance/chart/AAPL"))
            .respond_with(ResponseTemplate::new(500))
            .mount(&s)
            .await;
        let (c, _) = client_recording_sleeps(&s, Client::builder().lang(lang)).await;
        let err = c
            .chart_range("AAPL", &ChartParams::with_range("1y", "1d"))
            .await
            .unwrap_err();
        assert!(matches!(err, Error::Exhausted { attempts: 4, .. }), "{err}");
        assert!(err.to_string().contains(text), "{lang:?}: {err}");
    }
}

#[tokio::test]
async fn invalid_params_are_reported_in_the_client_language() {
    let s = server().await;
    let mut seen = Vec::new();
    for lang in Lang::ALL {
        let c = builder(&s).lang(lang).build().await.unwrap();
        let err = c.chart_range("AAPL", &ChartParams::default()).await.unwrap_err();
        assert!(matches!(err, Error::InvalidParams(_)), "{err}");
        seen.push(err.to_string());
    }
    assert!(seen[0].contains("range or start is missing"), "{seen:?}");
    assert!(seen[1].contains("falta range o start"), "{seen:?}");
    assert!(seen[2].contains("缺少 range 或 start"), "{seen:?}");
    assert!(seen[3].contains("range または start"), "{seen:?}");
}

#[test]
fn signals_have_text_in_every_language() {
    let all: Vec<&str> = Lang::ALL
        .iter()
        .flat_map(|l| {
            [
                Cross::Golden.text(*l),
                Cross::Death.text(*l),
                RsiSignal::Overbought.text(*l),
                RsiSignal::Oversold.text(*l),
                BbSignal::AboveUpper.text(*l),
                BbSignal::BelowLower.text(*l),
            ]
        })
        .collect();
    assert!(all.iter().all(|t| !t.is_empty()));
    assert_eq!(Cross::Golden.text(Lang::Zh), "金叉");
    assert_eq!(RsiSignal::Oversold.text(Lang::Ja), "売られ過ぎ");
    assert_eq!(BbSignal::AboveUpper.text(Lang::Es), "Sobre banda superior");
}
