// Compara los indicadores y métricas de riesgo con valores de referencia precalculados sobre la misma serie.
// Autor: Luis Oyanader C + Claude
// Fecha: 2026-12-17

mod common;

use rohoo::*;
use serde_json::Value;

struct Golden(Value);

impl Golden {
    fn load() -> Golden {
        Golden(serde_json::from_str(&common::fixture("golden_indicators.json")).unwrap())
    }

    fn col(&self, key: &str) -> Vec<f64> {
        self.0[key]
            .as_array()
            .unwrap_or_else(|| panic!("falta {key}"))
            .iter()
            .map(|v| v.as_f64().unwrap_or(f64::NAN))
            .collect()
    }

    fn strings(&self, key: &str) -> Vec<String> {
        self.0[key]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect()
    }
}

#[track_caller]
fn same(name: &str, got: &[f64], want: &[f64]) {
    assert_eq!(got.len(), want.len(), "{name}: largo");
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        let ok = (g.is_nan() && w.is_nan()) || (g - w).abs() <= 1e-9 * w.abs().max(1.0);
        assert!(ok, "{name}[{i}]: calculado {g} vs referencia {w}");
    }
}

#[test]
fn indicators_match_reference() {
    let g = Golden::load();
    let (h, l, c, v) = (g.col("highs"), g.col("lows"), g.col("closes"), g.col("volumes"));
    let vn = g.col("volumes_nan");
    assert!(vn.iter().filter(|x| x.is_nan()).count() == 3);

    same("sma10", &sma(&c, 10), &g.col("sma10"));
    same("ema10", &ema(&c, 10), &g.col("ema10"));
    same("rsi14", &rsi(&c, 14), &g.col("rsi14"));
    let (line, sig, hist) = macd(&c, 12, 26, 9);
    same("macd_line", &line, &g.col("macd_line"));
    same("macd_sig", &sig, &g.col("macd_sig"));
    same("macd_hist", &hist, &g.col("macd_hist"));
    let (up, mid, lo) = bollinger(&c, 20, 2.0);
    same("bb_upper", &up, &g.col("bb_upper"));
    same("bb_mid", &mid, &g.col("bb_mid"));
    same("bb_lower", &lo, &g.col("bb_lower"));
    same("atr14", &atr(&h, &l, &c, 14).unwrap(), &g.col("atr14"));
    let (k, d) = stochastic(&h, &l, &c, 14, 3).unwrap();
    same("stoch_k", &k, &g.col("stoch_k"));
    same("stoch_d", &d, &g.col("stoch_d"));
    same("willr14", &williams_r(&h, &l, &c, 14).unwrap(), &g.col("willr14"));
    same("adx14", &adx(&h, &l, &c, 14).unwrap(), &g.col("adx14"));
    same("obv", &obv(&c, &v).unwrap(), &g.col("obv"));
    same("vwap", &vwap(&h, &l, &c, &v).unwrap(), &g.col("vwap"));
    same("mfi14", &mfi(&h, &l, &c, &v, 14).unwrap(), &g.col("mfi14"));
    same(
        "mfi14_nan",
        &mfi(&h, &l, &c, &vn, 14).unwrap(),
        &g.col("mfi14_nan"),
    );
    same(
        "mfi14_skip",
        &mfi_skip_nan(&h, &l, &c, &vn, 14).unwrap(),
        &g.col("mfi14_skip"),
    );
}

#[test]
fn indicator_set_and_signals_match_reference() {
    let g = Golden::load();
    let (h, l, c, v) = (g.col("highs"), g.col("lows"), g.col("closes"), g.col("volumes"));
    let set = compute_indicators_columns(&h, &l, &c, &v);
    let pick = |f: fn(&IndicatorSet) -> f64| set.iter().map(f).collect::<Vec<_>>();
    same("set_sma20", &pick(|s| s.sma20), &g.col("set_sma20"));
    same("set_macd_hist", &pick(|s| s.macd_hist), &g.col("set_macd_hist"));
    same("set_adx14", &pick(|s| s.adx14), &g.col("set_adx14"));
    same("set_vwap", &pick(|s| s.vwap), &g.col("set_vwap"));

    let text = |f: fn(&IndicatorSet) -> Option<String>| {
        set.iter().map(|s| f(s).unwrap_or_default()).collect::<Vec<_>>()
    };
    assert_eq!(
        text(|s| s.cross_signal.map(|x| x.text(Lang::Es).to_string())),
        g.strings("set_cross")
    );
    assert_eq!(
        text(|s| s.rsi_signal.map(|x| x.text(Lang::Es).to_string())),
        g.strings("set_rsi_signal")
    );
    assert_eq!(
        text(|s| s.bb_signal.map(|x| x.text(Lang::Es).to_string())),
        g.strings("set_bb_signal")
    );

    let want: Vec<i8> = g.0["crossovers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_i64().unwrap() as i8)
        .collect();
    assert_eq!(crossovers(&sma(&c, 5), &sma(&c, 15)).unwrap(), want);
}

#[test]
fn risk_metrics_match_reference() {
    let g = Golden::load();
    let c = g.col("closes");
    same("returns", &returns(&c), &g.col("returns"));
    same("log_returns", &log_returns(&c), &g.col("log_returns"));
    let vol = g.0["volatility"].as_f64().unwrap();
    assert!(
        (volatility(&returns(&c), 252.0) - vol).abs() < 1e-12,
        "volatilidad"
    );
    let dd = max_drawdown(&c);
    let want = &g.0["max_drawdown"];
    assert!((dd.depth - want["depth"].as_f64().unwrap()).abs() < 1e-12);
    assert_eq!(
        dd.peak.map(|p| p as i64).unwrap_or(-1),
        want["peak"].as_i64().unwrap()
    );
    assert_eq!(
        dd.trough.map(|p| p as i64).unwrap_or(-1),
        want["trough"].as_i64().unwrap()
    );
}
