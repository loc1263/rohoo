// Algoritmos de análisis técnico (medias móviles, osciladores, volatilidad y señales); no validan parámetros.
// Autor: Luis Oyanader C + Claude
// Fecha: 2026-12-17

fn nans(n: usize) -> Vec<f64> {
    vec![f64::NAN; n]
}

fn first_non_nan(values: &[f64]) -> Option<usize> {
    values.iter().position(|v| !v.is_nan())
}

/// Media móvil simple de `period` puntos; los primeros `period - 1` valores
/// quedan en NaN por falta de historia.
pub(crate) fn sma(values: &[f64], period: usize) -> Vec<f64> {
    (0..values.len())
        .map(|i| {
            if i + 1 < period {
                f64::NAN
            } else {
                values[i + 1 - period..=i].iter().sum::<f64>() / period as f64
            }
        })
        .collect()
}

/// Media móvil exponencial de `period` puntos, semillada con la SMA de los
/// primeros `period` valores no-NaN de la serie (lo que permite encadenarla
/// sobre series que ya empiezan con NaN, como la línea MACD).
pub(crate) fn ema(values: &[f64], period: usize) -> Vec<f64> {
    let mut out = nans(values.len());
    let Some(start) = first_non_nan(values) else {
        return out;
    };
    if values.len() - start < period {
        return out;
    }
    let seed = values[start..start + period].iter().sum::<f64>() / period as f64;
    let seed_idx = start + period - 1;
    out[seed_idx] = seed;
    let k = 2.0 / (period as f64 + 1.0);
    for i in seed_idx + 1..values.len() {
        out[i] = values[i] * k + out[i - 1] * (1.0 - k);
    }
    out
}

/// Suavizado de Wilder (usado por ATR/ADX): la semilla es la media simple de
/// los primeros `period` valores no-NaN, y de ahí en adelante
/// `out[i] = (out[i-1] * (period-1) + values[i]) / period`.
pub(crate) fn wilder_smooth(values: &[f64], period: usize) -> Vec<f64> {
    let mut out = nans(values.len());
    let Some(start) = first_non_nan(values) else {
        return out;
    };
    if values.len() - start < period {
        return out;
    }
    let seed_idx = start + period - 1;
    out[seed_idx] = values[start..=seed_idx].iter().sum::<f64>() / period as f64;
    let p = period as f64;
    for i in seed_idx + 1..values.len() {
        out[i] = (out[i - 1] * (p - 1.0) + values[i]) / p;
    }
    out
}

/// RSI de Wilder sobre `period` puntos. Los primeros `period` valores quedan en NaN.
pub(crate) fn rsi(closes: &[f64], period: usize) -> Vec<f64> {
    let n = closes.len();
    let mut out = nans(n);
    if n < period + 1 {
        return out;
    }
    let p = period as f64;
    let (mut gain_sum, mut loss_sum) = (0.0, 0.0);
    for i in 1..=period {
        let diff = closes[i] - closes[i - 1];
        if diff > 0.0 {
            gain_sum += diff;
        } else {
            loss_sum += -diff;
        }
    }
    let (mut avg_gain, mut avg_loss) = (gain_sum / p, loss_sum / p);
    out[period] = rsi_from_averages(avg_gain, avg_loss);
    for i in period + 1..n {
        let diff = closes[i] - closes[i - 1];
        let (gain, loss) = if diff > 0.0 { (diff, 0.0) } else { (0.0, -diff) };
        avg_gain = (avg_gain * (p - 1.0) + gain) / p;
        avg_loss = (avg_loss * (p - 1.0) + loss) / p;
        out[i] = rsi_from_averages(avg_gain, avg_loss);
    }
    out
}

fn rsi_from_averages(avg_gain: f64, avg_loss: f64) -> f64 {
    if avg_loss == 0.0 {
        return if avg_gain == 0.0 { 50.0 } else { 100.0 };
    }
    100.0 - 100.0 / (1.0 + avg_gain / avg_loss)
}

/// Línea MACD (rápida - lenta), su señal (EMA de `signal` puntos de la línea)
/// y el histograma (línea - señal).
pub(crate) fn macd(fast: &[f64], slow: &[f64], signal: usize) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let line: Vec<f64> = fast.iter().zip(slow).map(|(f, s)| f - s).collect();
    let sig = ema(&line, signal);
    let hist = line.iter().zip(&sig).map(|(l, s)| l - s).collect();
    (line, sig, hist)
}

/// Bandas de Bollinger: banda media (SMA de `period` puntos) y bandas
/// superior/inferior a `num_std_dev` desviaciones estándar poblacionales de
/// esa misma ventana. Devuelve `(upper, middle, lower)`.
pub(crate) fn bollinger(closes: &[f64], period: usize, num_std_dev: f64) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let middle = sma(closes, period);
    let n = closes.len();
    let (mut upper, mut lower) = (nans(n), nans(n));
    for i in 0..n {
        if middle[i].is_nan() {
            continue;
        }
        let sum_sq: f64 = closes[i + 1 - period..=i]
            .iter()
            .map(|c| (c - middle[i]).powi(2))
            .sum();
        let std = (sum_sq / period as f64).sqrt();
        upper[i] = middle[i] + num_std_dev * std;
        lower[i] = middle[i] - num_std_dev * std;
    }
    (upper, middle, lower)
}

/// On-Balance Volume: arranca en 0 y acumula +volumen si el cierre sube,
/// -volumen si baja, y se mantiene igual si no cambia.
pub(crate) fn obv(closes: &[f64], volumes: &[f64]) -> Vec<f64> {
    let mut out = vec![0.0; closes.len()];
    for i in 1..closes.len() {
        out[i] = if closes[i] > closes[i - 1] {
            out[i - 1] + volumes[i]
        } else if closes[i] < closes[i - 1] {
            out[i - 1] - volumes[i]
        } else {
            out[i - 1]
        };
    }
    out
}

/// True Range de cada barra: el mayor entre el rango intradía y la distancia
/// al cierre anterior (la primera barra usa solo el rango intradía).
pub(crate) fn true_range(highs: &[f64], lows: &[f64], closes: &[f64]) -> Vec<f64> {
    (0..closes.len())
        .map(|i| {
            let hl = highs[i] - lows[i];
            if i == 0 {
                return hl;
            }
            let hc = (highs[i] - closes[i - 1]).abs();
            let lc = (lows[i] - closes[i - 1]).abs();
            // f64::max ignora el NaN, así que se propaga a mano como math.Max de Go.
            [hl, hc, lc].into_iter().fold(f64::NEG_INFINITY, |a, b| {
                if a.is_nan() || b.is_nan() {
                    f64::NAN
                } else {
                    a.max(b)
                }
            })
        })
        .collect()
}

/// Average True Range: suavizado de Wilder sobre el True Range.
pub(crate) fn atr(highs: &[f64], lows: &[f64], closes: &[f64], period: usize) -> Vec<f64> {
    wilder_smooth(&true_range(highs, lows, closes), period)
}

/// Máximo y mínimo de la ventana de `period` barras que termina en `i`,
/// propagando NaN.
fn window_range(highs: &[f64], lows: &[f64], i: usize, period: usize) -> (f64, f64) {
    let (mut hh, mut ll) = (highs[i], lows[i]);
    for j in i + 1 - period..=i {
        hh = nan_max(hh, highs[j]);
        ll = nan_min(ll, lows[j]);
    }
    (hh, ll)
}

fn nan_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

fn nan_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

/// Oscilador Estocástico: %K es la posición del cierre dentro del rango
/// máximo/mínimo de las últimas `k_period` barras (0-100), y %D es la SMA de
/// `d_period` puntos de %K.
pub(crate) fn stochastic(
    highs: &[f64],
    lows: &[f64],
    closes: &[f64],
    k_period: usize,
    d_period: usize,
) -> (Vec<f64>, Vec<f64>) {
    let k: Vec<f64> = (0..closes.len())
        .map(|i| {
            if i + 1 < k_period {
                return f64::NAN;
            }
            let (hh, ll) = window_range(highs, lows, i, k_period);
            if hh == ll {
                50.0
            } else {
                100.0 * (closes[i] - ll) / (hh - ll)
            }
        })
        .collect();
    let d = sma(&k, d_period);
    (k, d)
}

/// Williams %R de `period` puntos: igual que %K del estocástico pero en escala -100..0.
pub(crate) fn williams_r(highs: &[f64], lows: &[f64], closes: &[f64], period: usize) -> Vec<f64> {
    (0..closes.len())
        .map(|i| {
            if i + 1 < period {
                return f64::NAN;
            }
            let (hh, ll) = window_range(highs, lows, i, period);
            if hh == ll {
                -50.0
            } else {
                -100.0 * (hh - closes[i]) / (hh - ll)
            }
        })
        .collect()
}

/// Precio promedio ponderado por volumen, acumulado desde el inicio de la
/// serie (VWAP "anclado", no reiniciado por sesión).
pub(crate) fn vwap(highs: &[f64], lows: &[f64], closes: &[f64], volumes: &[f64]) -> Vec<f64> {
    let (mut cum_pv, mut cum_vol) = (0.0, 0.0);
    (0..closes.len())
        .map(|i| {
            let typical = (highs[i] + lows[i] + closes[i]) / 3.0;
            cum_pv += typical * volumes[i];
            cum_vol += volumes[i];
            if cum_vol == 0.0 {
                f64::NAN
            } else {
                cum_pv / cum_vol
            }
        })
        .collect()
}

/// Average Directional Index de Wilder: del movimiento direccional (+DM/-DM)
/// y el True Range, ambos suavizados, se deriva el DX de cada barra y luego se
/// suaviza de nuevo. Necesita del orden de `2 * period` barras para su primer valor.
pub(crate) fn adx(highs: &[f64], lows: &[f64], closes: &[f64], period: usize) -> Vec<f64> {
    let n = closes.len();
    let (mut plus_dm, mut minus_dm) = (vec![0.0; n], vec![0.0; n]);
    for i in 1..n {
        let up = highs[i] - highs[i - 1];
        let down = lows[i - 1] - lows[i];
        if up > down && up > 0.0 {
            plus_dm[i] = up;
        }
        if down > up && down > 0.0 {
            minus_dm[i] = down;
        }
    }
    let smooth_tr = wilder_smooth(&true_range(highs, lows, closes), period);
    let smooth_plus = wilder_smooth(&plus_dm, period);
    let smooth_minus = wilder_smooth(&minus_dm, period);

    let dx: Vec<f64> = (0..n)
        .map(|i| {
            if smooth_tr[i].is_nan() || smooth_tr[i] == 0.0 {
                return f64::NAN;
            }
            let plus_di = 100.0 * smooth_plus[i] / smooth_tr[i];
            let minus_di = 100.0 * smooth_minus[i] / smooth_tr[i];
            let sum = plus_di + minus_di;
            if sum == 0.0 {
                0.0
            } else {
                100.0 * (plus_di - minus_di).abs() / sum
            }
        })
        .collect();
    wilder_smooth(&dx, period)
}

/// Cruce entre una media rápida y una lenta en una barra.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cross {
    /// La rápida cruza hacia arriba a la lenta.
    Golden,
    /// La rápida cruza hacia abajo a la lenta.
    Death,
}

/// Cruces entre una media rápida (`fast`) y una lenta (`slow`).
pub(crate) fn cross_signals(fast: &[f64], slow: &[f64]) -> Vec<Option<Cross>> {
    let mut out = vec![None; fast.len()];
    for i in 1..fast.len() {
        if [fast[i], slow[i], fast[i - 1], slow[i - 1]]
            .iter()
            .any(|v| v.is_nan())
        {
            continue;
        }
        let prev = fast[i - 1] - slow[i - 1];
        let cur = fast[i] - slow[i];
        if prev <= 0.0 && cur > 0.0 {
            out[i] = Some(Cross::Golden);
        } else if prev >= 0.0 && cur < 0.0 {
            out[i] = Some(Cross::Death);
        }
    }
    out
}

/// Zona del RSI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RsiSignal {
    /// RSI >= 70.
    Overbought,
    /// RSI <= 30.
    Oversold,
}

pub(crate) fn rsi_signals(rsi: &[f64]) -> Vec<Option<RsiSignal>> {
    rsi.iter()
        .map(|v| {
            if v.is_nan() {
                None
            } else if *v >= 70.0 {
                Some(RsiSignal::Overbought)
            } else if *v <= 30.0 {
                Some(RsiSignal::Oversold)
            } else {
                None
            }
        })
        .collect()
}

/// Posición del cierre respecto de las Bandas de Bollinger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BbSignal {
    /// El cierre queda sobre la banda superior.
    AboveUpper,
    /// El cierre queda bajo la banda inferior.
    BelowLower,
}

pub(crate) fn bb_signals(closes: &[f64], upper: &[f64], lower: &[f64]) -> Vec<Option<BbSignal>> {
    (0..closes.len())
        .map(|i| {
            if upper[i].is_nan() || lower[i].is_nan() {
                None
            } else if closes[i] > upper[i] {
                Some(BbSignal::AboveUpper)
            } else if closes[i] < lower[i] {
                Some(BbSignal::BelowLower)
            } else {
                None
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: &[f64], b: &[f64]) {
        assert_eq!(a.len(), b.len(), "{a:?} vs {b:?}");
        for (x, y) in a.iter().zip(b) {
            assert!(
                (x.is_nan() && y.is_nan()) || (x - y).abs() < 1e-9,
                "{a:?} vs {b:?}"
            );
        }
    }

    const N: f64 = f64::NAN;

    #[test]
    fn sma_leaves_nan_without_history() {
        close(&sma(&[1.0, 2.0, 3.0, 4.0], 3), &[N, N, 2.0, 3.0]);
        close(&sma(&[1.0, 2.0], 5), &[N, N]);
        close(&sma(&[1.0, N, 3.0, 4.0], 2), &[N, N, N, 3.5]);
    }

    #[test]
    fn ema_is_seeded_with_the_sma_and_skips_leading_nan() {
        close(&ema(&[1.0, 2.0, 3.0, 4.0, 5.0], 3), &[N, N, 2.0, 3.0, 4.0]);
        close(&ema(&[N, N, 1.0, 2.0, 3.0, 4.0], 3), &[N, N, N, N, 2.0, 3.0]);
        close(&ema(&[1.0, 2.0], 3), &[N, N]);
        close(&ema(&[N, N], 1), &[N, N]);
        // k = 0.5 con period 3.
        close(&ema(&[3.0, 3.0, 3.0, 5.0], 3), &[N, N, 3.0, 4.0]);
    }

    #[test]
    fn wilder_smooth_seeds_with_the_mean() {
        close(&wilder_smooth(&[1.0, 2.0, 3.0, 4.0], 2), &[N, 1.5, 2.25, 3.125]);
        close(&wilder_smooth(&[1.0], 2), &[N]);
    }

    #[test]
    fn rsi_matches_wilder_on_known_data() {
        // Serie del libro de Wilder: gana 1 y pierde 1 alternando, RSI inicial 50.
        let c = [10.0, 11.0, 10.0, 11.0, 10.0];
        let r = rsi(&c, 2);
        close(&r[..2], &[N, N]);
        assert_eq!(r[2], 50.0);
        // Todo sube: RSI 100. Plano: 50.
        close(&rsi(&[1.0, 2.0, 3.0, 4.0], 2), &[N, N, 100.0, 100.0]);
        close(&rsi(&[5.0, 5.0, 5.0, 5.0], 2), &[N, N, 50.0, 50.0]);
        close(&rsi(&[1.0, 2.0], 2), &[N, N]);
    }

    #[test]
    fn macd_line_signal_and_histogram() {
        let fast = [N, 5.0, 6.0, 7.0, 8.0];
        let slow = [N, N, 4.0, 4.0, 4.0];
        let (line, sig, hist) = macd(&fast, &slow, 2);
        close(&line, &[N, N, 2.0, 3.0, 4.0]);
        close(&sig, &[N, N, N, 2.5, 3.5]);
        close(&hist, &[N, N, N, 0.5, 0.5]);
    }

    #[test]
    fn bollinger_uses_population_std() {
        let (u, m, l) = bollinger(&[1.0, 2.0, 3.0], 3, 2.0);
        let std = (2.0f64 / 3.0).sqrt();
        close(&m, &[N, N, 2.0]);
        close(&u, &[N, N, 2.0 + 2.0 * std]);
        close(&l, &[N, N, 2.0 - 2.0 * std]);
    }

    #[test]
    fn obv_accumulates_by_direction() {
        close(
            &obv(&[1.0, 2.0, 2.0, 1.0], &[10.0, 5.0, 7.0, 3.0]),
            &[0.0, 5.0, 5.0, 2.0],
        );
    }

    #[test]
    fn true_range_and_atr() {
        let (h, l, c) = ([10.0, 12.0, 11.0], [8.0, 9.0, 9.5], [9.0, 11.0, 10.0]);
        close(&true_range(&h, &l, &c), &[2.0, 3.0, 1.5]);
        close(&atr(&h, &l, &c, 2), &[N, 2.5, 2.0]);
    }

    #[test]
    fn stochastic_and_williams_use_the_window_range() {
        let h = [10.0, 12.0, 14.0, 13.0];
        let l = [8.0, 9.0, 10.0, 11.0];
        let c = [9.0, 11.0, 13.0, 12.0];
        let (k, d) = stochastic(&h, &l, &c, 3, 2);
        // Ventana [0..=2]: hh 14, ll 8 -> 100*(13-8)/6; [1..=3]: hh 14, ll 9 -> 100*(12-9)/5.
        close(&k, &[N, N, 100.0 * 5.0 / 6.0, 60.0]);
        close(&d, &[N, N, N, (100.0 * 5.0 / 6.0 + 60.0) / 2.0]);
        let w = williams_r(&h, &l, &c, 3);
        close(&w, &[N, N, -100.0 * 1.0 / 6.0, -100.0 * 2.0 / 5.0]);
        // Rango nulo.
        let (k, _) = stochastic(&[5.0, 5.0], &[5.0, 5.0], &[5.0, 5.0], 2, 1);
        close(&k, &[N, 50.0]);
        close(&williams_r(&[5.0, 5.0], &[5.0, 5.0], &[5.0, 5.0], 2), &[N, -50.0]);
    }

    #[test]
    fn vwap_is_anchored_and_nan_without_volume() {
        let v = vwap(&[3.0, 6.0], &[3.0, 6.0], &[3.0, 6.0], &[0.0, 10.0]);
        close(&v, &[N, 6.0]);
        let v = vwap(&[3.0, 6.0], &[3.0, 6.0], &[3.0, 6.0], &[10.0, 10.0]);
        close(&v, &[3.0, 4.5]);
    }

    #[test]
    fn adx_in_a_pure_uptrend_is_100() {
        let n = 12;
        let h: Vec<f64> = (0..n).map(|i| 10.0 + i as f64).collect();
        let l: Vec<f64> = h.iter().map(|x| x - 1.0).collect();
        let c: Vec<f64> = h.iter().map(|x| x - 0.5).collect();
        let a = adx(&h, &l, &c, 3);
        assert!(a[..4].iter().all(|v| v.is_nan()), "{a:?}");
        assert!((a[n - 1] - 100.0).abs() < 1e-9, "{a:?}");
    }

    #[test]
    fn signals() {
        let s = cross_signals(&[1.0, 3.0, 2.0, N, 4.0], &[2.0, 2.0, 3.0, 1.0, 1.0]);
        assert_eq!(s, vec![None, Some(Cross::Golden), Some(Cross::Death), None, None]);
        assert_eq!(
            rsi_signals(&[N, 70.0, 30.0, 50.0, 71.0]),
            vec![
                None,
                Some(RsiSignal::Overbought),
                Some(RsiSignal::Oversold),
                None,
                Some(RsiSignal::Overbought)
            ]
        );
        let b = bb_signals(&[5.0, 0.0, 2.0, 9.0], &[3.0, 3.0, 3.0, N], &[1.0, 1.0, 1.0, 1.0]);
        assert_eq!(
            b,
            vec![Some(BbSignal::AboveUpper), Some(BbSignal::BelowLower), None, None]
        );
    }
}
