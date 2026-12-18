// Métricas de riesgo sobre series de precios: retornos, volatilidad y máxima caída.
// Autor: Luis Oyanader C + Claude
// Fecha: 2026-12-17

/// Retornos simples `v[i]/v[i-1] - 1`, alineados con `values`: el primero es
/// NaN, y también los que tienen un valor NaN o un valor anterior 0 o NaN.
pub fn returns(values: &[f64]) -> Vec<f64> {
    period_returns(values, |cur, prev| cur / prev - 1.0)
}

/// Retornos logarítmicos `ln(v[i]/v[i-1])`, con las mismas reglas de NaN que
/// [`returns`] (también NaN si el cociente no es positivo).
pub fn log_returns(values: &[f64]) -> Vec<f64> {
    period_returns(values, |cur, prev| {
        let ratio = cur / prev;
        if ratio <= 0.0 {
            f64::NAN
        } else {
            ratio.ln()
        }
    })
}

fn period_returns(values: &[f64], f: impl Fn(f64, f64) -> f64) -> Vec<f64> {
    let mut out = vec![f64::NAN; values.len()];
    for i in 1..values.len() {
        let (cur, prev) = (values[i], values[i - 1]);
        if cur.is_nan() || prev.is_nan() || prev == 0.0 {
            continue;
        }
        out[i] = f(cur, prev);
    }
    out
}

/// Desviación estándar muestral (n-1) de los retornos no NaN, anualizada con
/// `sqrt(periods_per_year)` (252 para retornos diarios, 52 semanales, 12
/// mensuales; 1 para no anualizar). NaN si hay menos de dos retornos válidos o
/// `periods_per_year <= 0`.
pub fn volatility(returns: &[f64], periods_per_year: f64) -> f64 {
    if periods_per_year.is_nan() || periods_per_year <= 0.0 {
        return f64::NAN;
    }
    // Algoritmo de Welford.
    let (mut n, mut mean, mut m2) = (0u32, 0.0, 0.0);
    for r in returns.iter().filter(|r| !r.is_nan()) {
        n += 1;
        let d = r - mean;
        mean += d / n as f64;
        m2 += d * (r - mean);
    }
    if n < 2 {
        return f64::NAN;
    }
    (m2 / (n - 1) as f64).sqrt() * periods_per_year.sqrt()
}

/// La mayor caída desde un máximo previo de una serie.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drawdown {
    /// Fracción <= 0 (-0,25 = -25 %); 0 si no hubo caídas, NaN sin valores válidos.
    pub depth: f64,
    /// Índice del máximo de esa caída.
    pub peak: Option<usize>,
    /// Índice del mínimo de esa caída.
    pub trough: Option<usize>,
}

/// La mayor caída desde un máximo previo de la serie (precios o valor de un
/// portafolio), con los índices del máximo y del mínimo de esa caída. Ignora
/// los NaN. Sin caídas devuelve profundidad 0 y sin índices; sin valores
/// válidos, NaN.
pub fn max_drawdown(values: &[f64]) -> Drawdown {
    let mut dd = Drawdown {
        depth: 0.0,
        peak: None,
        trough: None,
    };
    let mut run_peak: Option<usize> = None;
    let mut valid = false;
    for (i, &v) in values.iter().enumerate() {
        if v.is_nan() {
            continue;
        }
        valid = true;
        let Some(p) = run_peak.filter(|p| v <= values[*p]) else {
            run_peak = Some(i);
            continue;
        };
        if values[p] <= 0.0 {
            continue;
        }
        let d = v / values[p] - 1.0;
        if d < dd.depth {
            dd = Drawdown {
                depth: d,
                peak: Some(p),
                trough: Some(i),
            };
        }
    }
    if !valid {
        dd.depth = f64::NAN;
    }
    dd
}

#[cfg(test)]
mod tests {
    use super::*;

    const N: f64 = f64::NAN;

    fn close(a: &[f64], b: &[f64]) {
        assert_eq!(a.len(), b.len(), "{a:?} vs {b:?}");
        for (x, y) in a.iter().zip(b) {
            assert!(
                (x.is_nan() && y.is_nan()) || (x - y).abs() < 1e-12,
                "{a:?} vs {b:?}"
            );
        }
    }

    #[test]
    fn simple_and_log_returns() {
        close(&returns(&[100.0, 110.0, 99.0]), &[N, 0.1, -0.1]);
        close(&log_returns(&[100.0, 110.0]), &[N, (1.1f64).ln()]);
        close(&returns(&[1.0, N, 2.0, 0.0, 3.0]), &[N, N, N, -1.0, N]);
        close(&log_returns(&[1.0, -2.0, 3.0]), &[N, N, N]);
        assert!(returns(&[]).is_empty());
    }

    #[test]
    fn volatility_is_the_annualized_sample_std() {
        let r = [0.01, -0.01, 0.01, -0.01];
        let std = (4.0 * 0.0001 / 3.0f64).sqrt();
        assert!((volatility(&r, 1.0) - std).abs() < 1e-12);
        assert!((volatility(&r, 252.0) - std * 252.0f64.sqrt()).abs() < 1e-12);
        assert!((volatility(&[N, 0.01, N, -0.01, 0.01, -0.01], 1.0) - std).abs() < 1e-12);
        assert!(volatility(&[0.01], 252.0).is_nan());
        assert!(volatility(&r, 0.0).is_nan());
        assert!(volatility(&r, N).is_nan());
    }

    #[test]
    fn max_drawdown_finds_peak_and_trough() {
        let d = max_drawdown(&[100.0, 120.0, 90.0, 110.0, 60.0, 130.0]);
        assert_eq!((d.peak, d.trough), (Some(1), Some(4)));
        assert!((d.depth - (-0.5)).abs() < 1e-12);
    }

    #[test]
    fn max_drawdown_edge_cases() {
        let up = max_drawdown(&[1.0, 2.0, 3.0]);
        assert_eq!((up.depth, up.peak, up.trough), (0.0, None, None));
        let nan = max_drawdown(&[N, N]);
        assert!(nan.depth.is_nan() && nan.peak.is_none());
        assert!(max_drawdown(&[]).depth.is_nan());
        let skip = max_drawdown(&[10.0, N, 5.0]);
        assert_eq!((skip.depth, skip.peak, skip.trough), (-0.5, Some(0), Some(2)));
        let zero_peak = max_drawdown(&[0.0, -1.0]);
        assert_eq!(zero_peak.depth, 0.0);
    }
}
