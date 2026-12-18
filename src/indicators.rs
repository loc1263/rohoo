// Indicadores técnicos sobre barras y columnas f64 con períodos configurables, y el conjunto estándar (IndicatorSet).
// Autor: Luis Oyanader C + Claude
// Fecha: 2026-12-17

use std::fmt;

use crate::bars::{closes, highs, lows, volumes, Bar};
use crate::ta::{self, BbSignal, Cross, RsiSignal};

impl fmt::Display for Cross {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Cross::Golden => "Golden Cross",
            Cross::Death => "Death Cross",
        })
    }
}

impl fmt::Display for RsiSignal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            RsiSignal::Overbought => "Sobrecompra",
            RsiSignal::Oversold => "Sobreventa",
        })
    }
}

impl fmt::Display for BbSignal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            BbSignal::AboveUpper => "Sobre banda superior",
            BbSignal::BelowLower => "Bajo banda inferior",
        })
    }
}

/// Los indicadores técnicos de una barra, alineados por índice con la serie de
/// entrada (`set[i]` corresponde a `bars[i]`). Los valores que todavía no
/// tienen suficiente historia (p. ej. `rsi14` en las primeras 14 barras)
/// quedan en `NaN`. Las señales derivadas son `None` cuando no aplican.
#[derive(Debug, Clone, PartialEq)]
pub struct IndicatorSet {
    pub sma20: f64,
    pub ema12: f64,
    pub ema26: f64,
    pub rsi14: f64,
    pub macd: f64,
    pub macd_signal: f64,
    pub macd_hist: f64,
    pub bb_upper: f64,
    pub bb_middle: f64,
    pub bb_lower: f64,
    pub obv: f64,
    pub volume_sma20: f64,
    pub atr14: f64,
    pub stoch_k: f64,
    pub stoch_d: f64,
    pub williams_r14: f64,
    pub vwap: f64,
    pub adx14: f64,

    /// `Golden` cuando SMA20 cruza hacia arriba a EMA26 en esta barra, `Death`
    /// cuando cruza hacia abajo.
    pub cross_signal: Option<Cross>,
    /// `Overbought` si RSI14 >= 70, `Oversold` si RSI14 <= 30.
    pub rsi_signal: Option<RsiSignal>,
    /// Cuando el cierre queda fuera de las Bandas de Bollinger.
    pub bb_signal: Option<BbSignal>,
}

/// Calcula el conjunto estándar de indicadores de una serie ordenada
/// cronológicamente: SMA20 y EMA12/26 de cierre, RSI14 (suavizado de Wilder),
/// MACD(12,26,9), Bandas de Bollinger (20, 2 desviaciones estándar), ATR14,
/// Oscilador Estocástico(14,3), Williams %R14, ADX14, VWAP anclado al inicio de
/// la serie, OBV y SMA20 de volumen, más señales derivadas (cruce SMA/EMA, zona
/// de RSI, ruptura de Bollinger).
///
/// Usa los precios tal cual vienen; para indicadores sobre precios ajustados,
/// pasar [`auto_adjust(bars)`](crate::auto_adjust).
pub fn compute_indicators(bars: &[Bar]) -> Vec<IndicatorSet> {
    compute_indicators_columns(&highs(bars), &lows(bars), &closes(bars), &volumes(bars))
}

/// [`compute_indicators`] sobre columnas ya extraídas (del mismo largo).
pub fn compute_indicators_columns(
    highs: &[f64],
    lows: &[f64],
    closes: &[f64],
    volumes: &[f64],
) -> Vec<IndicatorSet> {
    let sma20 = ta::sma(closes, 20);
    let ema12 = ta::ema(closes, 12);
    let ema26 = ta::ema(closes, 26);
    let rsi14 = ta::rsi(closes, 14);
    let (macd_line, macd_signal, macd_hist) = ta::macd(&ema12, &ema26, 9);
    let (bb_upper, bb_middle, bb_lower) = ta::bollinger(closes, 20, 2.0);
    let obv = ta::obv(closes, volumes);
    let volume_sma20 = ta::sma(volumes, 20);
    let atr14 = ta::atr(highs, lows, closes, 14);
    let (stoch_k, stoch_d) = ta::stochastic(highs, lows, closes, 14, 3);
    let williams_r14 = ta::williams_r(highs, lows, closes, 14);
    let vwap = ta::vwap(highs, lows, closes, volumes);
    let adx14 = ta::adx(highs, lows, closes, 14);

    let cross = ta::cross_signals(&sma20, &ema26);
    let rsi_sig = ta::rsi_signals(&rsi14);
    let bb_sig = ta::bb_signals(closes, &bb_upper, &bb_lower);

    (0..closes.len())
        .map(|i| IndicatorSet {
            sma20: sma20[i],
            ema12: ema12[i],
            ema26: ema26[i],
            rsi14: rsi14[i],
            macd: macd_line[i],
            macd_signal: macd_signal[i],
            macd_hist: macd_hist[i],
            bb_upper: bb_upper[i],
            bb_middle: bb_middle[i],
            bb_lower: bb_lower[i],
            obv: obv[i],
            volume_sma20: volume_sma20[i],
            atr14: atr14[i],
            stoch_k: stoch_k[i],
            stoch_d: stoch_d[i],
            williams_r14: williams_r14[i],
            vwap: vwap[i],
            adx14: adx14[i],
            cross_signal: cross[i],
            rsi_signal: rsi_sig[i],
            bb_signal: bb_sig[i],
        })
        .collect()
}

// Indicadores sueltos sobre columnas f64, con períodos configurables.
// Convenciones comunes:
//  - El resultado está alineado por índice con la entrada y tiene su mismo largo.
//  - Los puntos sin historia suficiente quedan en NaN.
//  - Un período < 1 devuelve todo NaN.
//  - Las funciones con varias columnas devuelven `None` si no tienen todas el mismo largo.
//  - Un NaN en la entrada se propaga: en las medias móviles, a cada ventana
//    que lo contiene; en las que acumulan (EMA, RSI, ATR, ADX, MACD, OBV,
//    VWAP), a todos los puntos siguientes.

fn nan_series(n: usize) -> Vec<f64> {
    vec![f64::NAN; n]
}

fn same_len(cols: &[&[f64]]) -> bool {
    cols.iter().all(|c| c.len() == cols[0].len())
}

/// Media móvil simple de `period` puntos.
pub fn sma(values: &[f64], period: usize) -> Vec<f64> {
    if period < 1 {
        return nan_series(values.len());
    }
    ta::sma(values, period)
}

/// Media móvil exponencial de `period` puntos (factor 2/(period+1)),
/// semillada con la SMA de los primeros `period` valores no-NaN.
pub fn ema(values: &[f64], period: usize) -> Vec<f64> {
    if period < 1 {
        return nan_series(values.len());
    }
    ta::ema(values, period)
}

/// Relative Strength Index de Wilder de `period` puntos (0..100; 14 es el
/// estándar). Los primeros `period` valores quedan en NaN.
pub fn rsi(closes: &[f64], period: usize) -> Vec<f64> {
    if period < 1 {
        return nan_series(closes.len());
    }
    ta::rsi(closes, period)
}

/// Línea MACD (EMA fast - EMA slow), su señal (EMA de `signal` puntos de la
/// línea) y el histograma (línea - señal). Devuelve `(line, signal, hist)`; el
/// estándar es `macd(closes, 12, 26, 9)`.
pub fn macd(closes: &[f64], fast: usize, slow: usize, signal: usize) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    if fast < 1 || slow < 1 || signal < 1 {
        let n = closes.len();
        return (nan_series(n), nan_series(n), nan_series(n));
    }
    ta::macd(&ta::ema(closes, fast), &ta::ema(closes, slow), signal)
}

/// Bandas de Bollinger: la media (SMA de `period` puntos) y las bandas a
/// `num_std_dev` desviaciones estándar poblacionales de esa ventana. Devuelve
/// `(upper, middle, lower)`; el estándar es `bollinger(closes, 20, 2.0)`.
pub fn bollinger(closes: &[f64], period: usize, num_std_dev: f64) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    if period < 1 {
        let n = closes.len();
        return (nan_series(n), nan_series(n), nan_series(n));
    }
    ta::bollinger(closes, period, num_std_dev)
}

/// Average True Range de Wilder de `period` puntos.
pub fn atr(highs: &[f64], lows: &[f64], closes: &[f64], period: usize) -> Option<Vec<f64>> {
    if !same_len(&[highs, lows, closes]) {
        return None;
    }
    if period < 1 {
        return Some(nan_series(closes.len()));
    }
    Some(ta::atr(highs, lows, closes, period))
}

/// Oscilador Estocástico: %K es la posición del cierre en el rango
/// máximo/mínimo de las últimas `k_period` barras (0..100; 50 si el rango es
/// nulo) y %D, la SMA de `d_period` puntos de %K. El estándar es
/// `stochastic(h, l, c, 14, 3)`.
pub fn stochastic(
    highs: &[f64],
    lows: &[f64],
    closes: &[f64],
    k_period: usize,
    d_period: usize,
) -> Option<(Vec<f64>, Vec<f64>)> {
    if !same_len(&[highs, lows, closes]) {
        return None;
    }
    if k_period < 1 || d_period < 1 {
        return Some((nan_series(closes.len()), nan_series(closes.len())));
    }
    Some(ta::stochastic(highs, lows, closes, k_period, d_period))
}

/// Williams %R de `period` puntos (-100..0; -50 si el rango es nulo).
pub fn williams_r(highs: &[f64], lows: &[f64], closes: &[f64], period: usize) -> Option<Vec<f64>> {
    if !same_len(&[highs, lows, closes]) {
        return None;
    }
    if period < 1 {
        return Some(nan_series(closes.len()));
    }
    Some(ta::williams_r(highs, lows, closes, period))
}

/// Average Directional Index de Wilder de `period` puntos (necesita del orden
/// de `2 * period` barras antes de su primer valor).
pub fn adx(highs: &[f64], lows: &[f64], closes: &[f64], period: usize) -> Option<Vec<f64>> {
    if !same_len(&[highs, lows, closes]) {
        return None;
    }
    if period < 1 {
        return Some(nan_series(closes.len()));
    }
    Some(ta::adx(highs, lows, closes, period))
}

/// On-Balance Volume: arranca en 0 y suma el volumen si el cierre sube y lo
/// resta si baja.
pub fn obv(closes: &[f64], volumes: &[f64]) -> Option<Vec<f64>> {
    same_len(&[closes, volumes]).then(|| ta::obv(closes, volumes))
}

/// Precio típico (H+L+C)/3 ponderado por volumen, acumulado desde el inicio de
/// la serie (anclado, no reiniciado por sesión). NaN mientras el volumen
/// acumulado sea 0.
pub fn vwap(highs: &[f64], lows: &[f64], closes: &[f64], volumes: &[f64]) -> Option<Vec<f64>> {
    same_len(&[highs, lows, closes, volumes]).then(|| ta::vwap(highs, lows, closes, volumes))
}

fn typical_prices(highs: &[f64], lows: &[f64], closes: &[f64]) -> Vec<f64> {
    (0..closes.len())
        .map(|i| (highs[i] + lows[i] + closes[i]) / 3.0)
        .collect()
}

/// Money Flow Index de `period` puntos (0..100; 14 es el estándar): el RSI
/// ponderado por volumen. El flujo de cada barra es su precio típico (H+L+C)/3
/// por el volumen y cuenta como positivo o negativo según el precio típico
/// suba o baje respecto de la barra anterior; el MFI es `100 - 100/(1+r)`, con
/// `r` = flujo positivo / flujo negativo de las últimas `period` barras. Los
/// primeros `period` valores quedan en NaN. Sin flujo negativo vale 100 (si
/// además no hay flujo positivo, NaN). Un NaN en la entrada deja en NaN las
/// ventanas que lo contienen. `None` si las columnas no tienen el mismo largo.
pub fn mfi(highs: &[f64], lows: &[f64], closes: &[f64], volumes: &[f64], period: usize) -> Option<Vec<f64>> {
    if !same_len(&[highs, lows, closes, volumes]) {
        return None;
    }
    let n = closes.len();
    let mut out = nan_series(n);
    if period < 1 {
        return Some(out);
    }
    let typical = typical_prices(highs, lows, closes);
    for (i, slot) in out.iter_mut().enumerate().skip(period) {
        let (mut pos, mut neg) = (0.0, 0.0);
        let mut valid = true;
        for j in i + 1 - period..=i {
            let flow = typical[j] * volumes[j];
            if typical[j].is_nan() || typical[j - 1].is_nan() || flow.is_nan() {
                valid = false;
                break;
            }
            if typical[j] > typical[j - 1] {
                pos += flow;
            } else if typical[j] < typical[j - 1] {
                neg += flow;
            }
        }
        if !valid || (neg == 0.0 && pos == 0.0) {
            continue;
        }
        *slot = if neg == 0.0 {
            100.0
        } else {
            100.0 - 100.0 / (1.0 + pos / neg)
        };
    }
    Some(out)
}

/// [`mfi`] que, en vez de dejar en NaN toda ventana con un dato faltante,
/// ignora las barras incompletas: una barra sin high, low, close o volume (o
/// cuya barra anterior no tiene precio típico) no aporta flujo ni positivo ni
/// negativo, y el MFI se calcula con las demás barras de la ventana de
/// `period` barras. Útil con volúmenes que Yahoo deja vacíos de vez en
/// cuando. Los primeros `period` valores quedan en NaN; sin flujo negativo
/// vale 100 (NaN si tampoco hay positivo, o si ninguna barra de la ventana
/// aporta flujo). Sin datos faltantes da lo mismo que [`mfi`]. `None` si las
/// columnas no tienen el mismo largo.
pub fn mfi_skip_nan(
    highs: &[f64],
    lows: &[f64],
    closes: &[f64],
    volumes: &[f64],
    period: usize,
) -> Option<Vec<f64>> {
    if !same_len(&[highs, lows, closes, volumes]) {
        return None;
    }
    let n = closes.len();
    let mut out = nan_series(n);
    if period < 1 {
        return Some(out);
    }
    let typical = typical_prices(highs, lows, closes);
    // pos[i] y neg[i] son el flujo de la barra i (0 si la barra no aporta).
    let (mut pos, mut neg) = (vec![0.0; n], vec![0.0; n]);
    for i in 1..n {
        let flow = typical[i] * volumes[i];
        if flow.is_nan() || typical[i - 1].is_nan() {
            continue;
        }
        if typical[i] > typical[i - 1] {
            pos[i] = flow;
        } else if typical[i] < typical[i - 1] {
            neg[i] = flow;
        }
    }
    for (i, slot) in out.iter_mut().enumerate().skip(period) {
        let window = i + 1 - period..=i;
        let p: f64 = pos[window.clone()].iter().sum();
        let q: f64 = neg[window].iter().sum();
        if p == 0.0 && q == 0.0 {
            continue;
        }
        *slot = if q == 0.0 {
            100.0
        } else {
            100.0 - 100.0 / (1.0 + p / q)
        };
    }
    Some(out)
}

/// Marca los cruces entre una serie rápida y una lenta (p. ej. dos medias
/// móviles): +1 en la barra en que `fast` pasa a estar por encima de `slow`,
/// -1 cuando pasa a estar por debajo y 0 si no hay cruce o falta algún valor.
/// `None` si los largos no coinciden.
pub fn crossovers(fast: &[f64], slow: &[f64]) -> Option<Vec<i8>> {
    if !same_len(&[fast, slow]) {
        return None;
    }
    Some(
        ta::cross_signals(fast, slow)
            .into_iter()
            .map(|s| match s {
                Some(Cross::Golden) => 1,
                Some(Cross::Death) => -1,
                None => 0,
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use chrono_tz::Tz;

    const N: f64 = f64::NAN;

    fn close(a: &[f64], b: &[f64]) {
        assert_eq!(a.len(), b.len(), "{a:?} vs {b:?}");
        for (x, y) in a.iter().zip(b) {
            assert!(
                (x.is_nan() && y.is_nan()) || (x - y).abs() < 1e-9,
                "{a:?} vs {b:?}"
            );
        }
    }

    fn bars(closes: &[f64]) -> Vec<Bar> {
        closes
            .iter()
            .enumerate()
            .map(|(i, c)| Bar {
                time: Tz::UTC.with_ymd_and_hms(2024, 1, 1, 0, 0, 0).unwrap()
                    + chrono::Duration::days(i as i64),
                open: *c,
                high: c + 1.0,
                low: c - 1.0,
                close: *c,
                adj_close: *c,
                volume: 100.0 + i as f64,
            })
            .collect()
    }

    #[test]
    fn period_below_one_gives_all_nan() {
        for out in [sma(&[1.0, 2.0], 0), ema(&[1.0, 2.0], 0), rsi(&[1.0, 2.0], 0)] {
            assert!(out.len() == 2 && out.iter().all(|v| v.is_nan()));
        }
        let (a, b, c) = macd(&[1.0, 2.0], 0, 26, 9);
        assert!([a, b, c]
            .iter()
            .all(|s| s.len() == 2 && s.iter().all(|v| v.is_nan())));
        let (a, _, _) = bollinger(&[1.0], 0, 2.0);
        assert!(a[0].is_nan());
        assert!(atr(&[1.0], &[1.0], &[1.0], 0).unwrap()[0].is_nan());
        assert!(stochastic(&[1.0], &[1.0], &[1.0], 0, 3).unwrap().0[0].is_nan());
        assert!(williams_r(&[1.0], &[1.0], &[1.0], 0).unwrap()[0].is_nan());
        assert!(adx(&[1.0], &[1.0], &[1.0], 0).unwrap()[0].is_nan());
        assert!(mfi(&[1.0], &[1.0], &[1.0], &[1.0], 0).unwrap()[0].is_nan());
        assert!(mfi_skip_nan(&[1.0], &[1.0], &[1.0], &[1.0], 0).unwrap()[0].is_nan());
    }

    #[test]
    fn mismatched_columns_give_none() {
        let (a, b) = ([1.0, 2.0], [1.0]);
        assert!(atr(&a, &a, &b, 2).is_none());
        assert!(stochastic(&a, &a, &b, 2, 2).is_none());
        assert!(williams_r(&a, &a, &b, 2).is_none());
        assert!(adx(&a, &a, &b, 2).is_none());
        assert!(obv(&a, &b).is_none());
        assert!(vwap(&a, &a, &a, &b).is_none());
        assert!(mfi(&a, &a, &a, &b, 2).is_none());
        assert!(mfi_skip_nan(&a, &a, &a, &b, 2).is_none());
        assert!(crossovers(&a, &b).is_none());
    }

    #[test]
    fn mfi_known_values() {
        // Típico = cierre (h = l = c). Flujos: +20 (sube), +30 (sube), -20 (baja).
        let c = [10.0, 11.0, 12.0, 11.0];
        let v = [1.0, 2.0, 2.5, 20.0 / 11.0];
        let out = mfi(&c, &c, &c, &v, 3).unwrap();
        close(&out[..3], &[N, N, N]);
        // pos = 11*2 + 12*2.5 = 52; neg = 11 * 20/11 = 20 -> 100 - 100/(1 + 52/20).
        assert!((out[3] - (100.0 - 100.0 / (1.0 + 52.0 / 20.0))).abs() < 1e-9);
        // Solo sube: 100; plano: NaN.
        close(
            &mfi(&[1.0, 2.0, 3.0], &[1.0, 2.0, 3.0], &[1.0, 2.0, 3.0], &[1.0; 3], 2).unwrap(),
            &[N, N, 100.0],
        );
        close(
            &mfi(&[1.0; 3], &[1.0; 3], &[1.0; 3], &[1.0; 3], 2).unwrap(),
            &[N, N, N],
        );
    }

    #[test]
    fn mfi_skip_nan_ignores_incomplete_bars_but_mfi_does_not() {
        let c = [10.0, 11.0, 12.0, 11.0, 13.0, 14.0];
        let mut v = [1.0, 2.0, 2.0, 2.0, 2.0, 2.0];
        let clean = mfi(&c, &c, &c, &v, 3).unwrap();
        close(&mfi_skip_nan(&c, &c, &c, &v, 3).unwrap(), &clean);
        v[3] = N;
        let strict = mfi(&c, &c, &c, &v, 3).unwrap();
        let lenient = mfi_skip_nan(&c, &c, &c, &v, 3).unwrap();
        assert!(strict[3].is_nan() && strict[4].is_nan() && strict[5].is_nan());
        assert!(lenient[3..].iter().all(|x| !x.is_nan()), "{lenient:?}");
    }

    #[test]
    fn crossovers_marks_both_directions() {
        assert_eq!(
            crossovers(&[1.0, 3.0, 2.0], &[2.0, 2.0, 3.0]).unwrap(),
            vec![0, 1, -1]
        );
    }

    #[test]
    fn compute_indicators_is_aligned_and_consistent_with_the_loose_functions() {
        let closes: Vec<f64> = (0..60)
            .map(|i| 100.0 + (i as f64 * 0.7).sin() * 5.0 + i as f64 * 0.3)
            .collect();
        let b = bars(&closes);
        let set = compute_indicators(&b);
        assert_eq!(set.len(), 60);
        assert!(set[0].sma20.is_nan() && !set[19].sma20.is_nan());
        assert!(set[13].rsi14.is_nan() && !set[14].rsi14.is_nan());
        close(
            &set.iter().map(|s| s.sma20).collect::<Vec<_>>(),
            &sma(&closes, 20),
        );
        close(
            &set.iter().map(|s| s.ema26).collect::<Vec<_>>(),
            &ema(&closes, 26),
        );
        close(
            &set.iter().map(|s| s.rsi14).collect::<Vec<_>>(),
            &rsi(&closes, 14),
        );
        let (line, sig, hist) = macd(&closes, 12, 26, 9);
        close(&set.iter().map(|s| s.macd).collect::<Vec<_>>(), &line);
        close(&set.iter().map(|s| s.macd_signal).collect::<Vec<_>>(), &sig);
        close(&set.iter().map(|s| s.macd_hist).collect::<Vec<_>>(), &hist);
        let (h, l) = (crate::bars::highs(&b), crate::bars::lows(&b));
        close(
            &set.iter().map(|s| s.adx14).collect::<Vec<_>>(),
            &adx(&h, &l, &closes, 14).unwrap(),
        );
        assert!(set
            .iter()
            .all(|s| s.rsi_signal.is_none() || s.rsi14 >= 70.0 || s.rsi14 <= 30.0));
    }

    #[test]
    fn signals_have_the_original_texts() {
        assert_eq!(Cross::Golden.to_string(), "Golden Cross");
        assert_eq!(Cross::Death.to_string(), "Death Cross");
        assert_eq!(RsiSignal::Overbought.to_string(), "Sobrecompra");
        assert_eq!(RsiSignal::Oversold.to_string(), "Sobreventa");
        assert_eq!(BbSignal::AboveUpper.to_string(), "Sobre banda superior");
        assert_eq!(BbSignal::BelowLower.to_string(), "Bajo banda inferior");
    }

    #[test]
    fn a_nan_in_the_input_propagates() {
        let mut c = vec![1.0, 2.0, 3.0, N, 5.0, 6.0, 7.0];
        let s = sma(&c, 2);
        assert!(s[3].is_nan() && s[4].is_nan() && !s[5].is_nan());
        c[0] = 1.0;
        assert!(
            rsi(&c, 2)[6].is_nan(),
            "el RSI acumulado queda en NaN tras un NaN"
        );
    }
}
