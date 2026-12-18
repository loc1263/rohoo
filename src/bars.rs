// Operaciones sobre series de Bar: ajuste por dividendos/splits, fechas, serie mensual, columnas y huecos.
// Autor: Luis Oyanader C + Claude
// Fecha: 2026-12-17

use std::collections::BTreeMap;
use std::time::Duration;

use chrono::{DateTime, Datelike, TimeZone, Utc};
use chrono_tz::Tz;

/// Una barra de precio con valores tipados.
///
/// Criterio para los `null` de Yahoo: si la respuesta trae la serie `adjclose`,
/// la barra se descarta cuando su `adj_close` es null (nunca se mezcla un
/// cierre sin ajustar en una serie ajustada); si no trae `adjclose`,
/// `adj_close` = `close` y se descartan las barras con `close` null. Cualquier
/// otro campo null (open, high, low, close o volume) queda en `NaN`, nunca en 0.
#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    /// En la zona horaria del exchange ([`ChartMeta::location`]).
    pub time: DateTime<Tz>,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub adj_close: f64,
    pub volume: f64,
}

/// Metadatos del símbolo que devuelve chart.
#[derive(Debug, Clone, PartialEq)]
pub struct ChartMeta {
    pub symbol: String,
    pub currency: String,
    pub instrument_type: String,
    pub exchange_timezone_name: String,
    /// Zona de `exchange_timezone_name`, o UTC si no existe o no se reconoce.
    pub location: Tz,
}

/// Resultado tipado de `Client::chart_range`.
#[derive(Debug, Clone, PartialEq)]
pub struct ChartResult {
    pub meta: ChartMeta,
    /// En orden cronológico, sin las barras cuyo `adj_close` es null (ver [`Bar`]).
    pub bars: Vec<Bar>,
    /// Dividendos por fecha `YYYY-MM-DD` (UTC).
    pub dividends: BTreeMap<String, f64>,
    /// Splits por fecha `YYYY-MM-DD` (UTC), como numerador/denominador.
    pub splits: BTreeMap<String, f64>,
}

/// Copia de `bars` ajustada por dividendos y splits, como `auto_adjust=True`
/// de yfinance: `close` = `adj_close` y open, high y low se escalan con el
/// mismo factor `adj_close / close`. Si `close` es 0 o NaN, o `adj_close` es
/// NaN, el factor es 1. `time` y `volume` no cambian.
pub fn auto_adjust(bars: &[Bar]) -> Vec<Bar> {
    bars.iter()
        .map(|b| {
            let f = if b.close != 0.0 && !b.close.is_nan() && !b.adj_close.is_nan() {
                b.adj_close / b.close
            } else {
                1.0
            };
            Bar {
                time: b.time,
                open: b.open * f,
                high: b.high * f,
                low: b.low * f,
                close: b.adj_close,
                adj_close: b.adj_close,
                volume: b.volume,
            }
        })
        .collect()
}

impl Bar {
    /// Fecha de la barra: medianoche del día de `time` en su misma zona (la del
    /// exchange en las barras de `chart_range`).
    pub fn date(&self) -> DateTime<chrono_tz::Tz> {
        let tz = self.time.timezone();
        let d = self.time.date_naive();
        let midnight = d.and_hms_opt(0, 0, 0).expect("00:00:00 es válida");
        // En zonas con salto horario a medianoche, la hora no existe o se repite.
        tz.from_local_datetime(&midnight)
            .earliest()
            .or_else(|| tz.from_local_datetime(&midnight).latest())
            .unwrap_or(self.time)
    }
}

/// Copia de `bars` con cada `time` llevado a [`Bar::date`], para indexar velas
/// diarias, semanales o mensuales por fecha (como yfinance). No usar con
/// barras intradía: varias quedarían con la misma hora.
pub fn at_midnight(bars: &[Bar]) -> Vec<Bar> {
    bars.iter()
        .map(|b| Bar {
            time: b.date(),
            ..b.clone()
        })
        .collect()
}

impl ChartResult {
    /// [`auto_adjust`] sobre `self.bars`.
    pub fn auto_adjusted(&self) -> Vec<Bar> {
        auto_adjust(&self.bars)
    }

    /// Una observación por mes calendario: la fecha es el día 1 a medianoche
    /// UTC del mes en que cae la barra según la zona del exchange, y el valor
    /// es su `adj_close`. Si hay dos barras en el mismo mes (típicamente la
    /// mensual y la "en vivo" del mes en curso), gana la de `time` más
    /// reciente; a igual `time`, la que aparece después en `bars`. El
    /// resultado queda en orden cronológico.
    pub fn monthly(&self) -> (Vec<DateTime<Utc>>, Vec<f64>) {
        let mut by_month: BTreeMap<(i32, u32), (DateTime<chrono_tz::Tz>, f64)> = BTreeMap::new();
        for b in &self.bars {
            let key = (b.time.year(), b.time.month());
            match by_month.get(&key) {
                Some((prev, _)) if b.time < *prev => {}
                _ => {
                    by_month.insert(key, (b.time, b.adj_close));
                }
            }
        }
        by_month
            .into_iter()
            .map(|((y, m), (_, adj))| (Utc.with_ymd_and_hms(y, m, 1, 0, 0, 0).unwrap(), adj))
            .unzip()
    }
}

fn column(bars: &[Bar], f: impl Fn(&Bar) -> f64) -> Vec<f64> {
    bars.iter().map(f).collect()
}

/// Los `open` de `bars`.
pub fn opens(bars: &[Bar]) -> Vec<f64> {
    column(bars, |b| b.open)
}

/// Los `high` de `bars`.
pub fn highs(bars: &[Bar]) -> Vec<f64> {
    column(bars, |b| b.high)
}

/// Los `low` de `bars`.
pub fn lows(bars: &[Bar]) -> Vec<f64> {
    column(bars, |b| b.low)
}

/// Los `close` de `bars`.
pub fn closes(bars: &[Bar]) -> Vec<f64> {
    column(bars, |b| b.close)
}

/// Los `adj_close` de `bars`.
pub fn adj_closes(bars: &[Bar]) -> Vec<f64> {
    column(bars, |b| b.adj_close)
}

/// Los `volume` de `bars`.
pub fn volumes(bars: &[Bar]) -> Vec<f64> {
    column(bars, |b| b.volume)
}

/// Un hueco inusual entre dos barras consecutivas: la diferencia de tiempo
/// entre ellas (`real`) supera `factor` veces el intervalo esperado de la
/// serie (`expected`).
#[derive(Debug, Clone, PartialEq)]
pub struct Gap {
    pub from: DateTime<chrono_tz::Tz>,
    pub to: DateTime<chrono_tz::Tz>,
    pub expected: Duration,
    pub real: Duration,
}

/// Revisa que las barras de `bars` (ordenadas cronológicamente) estén
/// separadas por aproximadamente el intervalo esperado, inferido como la
/// mediana de los deltas entre barras consecutivas (robusta frente a fines de
/// semana y feriados, que son la minoría en datos diarios), y devuelve los
/// huecos que superan `factor` veces esa mediana. Un `factor` de 5 es un punto
/// de partida razonable para velas diarias; para intradía puede necesitarse uno menor.
pub fn detect_gaps(bars: &[Bar], factor: f64) -> Vec<Gap> {
    if bars.len() < 2 {
        return Vec::new();
    }
    let deltas: Vec<i64> = bars
        .windows(2)
        .map(|w| (w[1].time - w[0].time).num_milliseconds())
        .collect();
    let mut sorted = deltas.clone();
    sorted.sort_unstable();
    let mid = sorted.len() / 2;
    let median = if sorted.len() % 2 == 1 {
        sorted[mid]
    } else {
        (sorted[mid - 1] + sorted[mid]) / 2
    };
    if median <= 0 {
        return Vec::new();
    }
    let dur = |ms: i64| Duration::from_millis(ms.max(0) as u64);
    deltas
        .iter()
        .enumerate()
        .filter(|(_, d)| **d as f64 > factor * median as f64)
        .map(|(i, d)| Gap {
            from: bars[i].time,
            to: bars[i + 1].time,
            expected: dur(median),
            real: dur(*d),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono_tz::Tz;

    fn bar(time: DateTime<Tz>, close: f64, adj: f64) -> Bar {
        Bar {
            time,
            open: close,
            high: close,
            low: close,
            close,
            adj_close: adj,
            volume: 10.0,
        }
    }

    fn ny(y: i32, m: u32, d: u32, h: u32) -> DateTime<Tz> {
        Tz::America__New_York.with_ymd_and_hms(y, m, d, h, 0, 0).unwrap()
    }

    fn result(bars: Vec<Bar>) -> ChartResult {
        ChartResult {
            meta: ChartMeta {
                symbol: "X".into(),
                currency: "USD".into(),
                instrument_type: "EQUITY".into(),
                exchange_timezone_name: "America/New_York".into(),
                location: Tz::America__New_York,
            },
            bars,
            dividends: Default::default(),
            splits: Default::default(),
        }
    }

    #[test]
    fn auto_adjust_scales_ohlc_with_the_adj_factor() {
        let b = Bar {
            time: ny(2024, 1, 2, 0),
            open: 100.0,
            high: 110.0,
            low: 90.0,
            close: 100.0,
            adj_close: 50.0,
            volume: 7.0,
        };
        let out = auto_adjust(std::slice::from_ref(&b));
        assert_eq!(
            (out[0].open, out[0].high, out[0].low, out[0].close),
            (50.0, 55.0, 45.0, 50.0)
        );
        assert_eq!(out[0].volume, 7.0);
        assert_eq!(b.close, 100.0, "no modifica la entrada");
    }

    #[test]
    fn auto_adjust_uses_factor_one_without_usable_ratio() {
        let mut b = bar(ny(2024, 1, 2, 0), 0.0, 5.0);
        b.open = 3.0;
        assert_eq!(auto_adjust(&[b.clone()])[0].open, 3.0);
        b.close = f64::NAN;
        assert_eq!(auto_adjust(&[b.clone()])[0].open, 3.0);
        b.close = 2.0;
        b.adj_close = f64::NAN;
        assert_eq!(auto_adjust(&[b])[0].open, 3.0);
    }

    #[test]
    fn at_midnight_keeps_the_zone() {
        let out = at_midnight(&[bar(ny(2024, 3, 5, 15), 1.0, 1.0)]);
        assert_eq!(out[0].time, ny(2024, 3, 5, 0));
        assert_eq!(out[0].time.timezone(), Tz::America__New_York);
    }

    #[test]
    fn monthly_takes_the_exchange_calendar_month() {
        let tokyo = Tz::Asia__Tokyo;
        // La barra mensual de marzo de Tokio es del 29 de febrero 15:00 UTC.
        let t = DateTime::from_timestamp(1_709_218_800, 0)
            .unwrap()
            .with_timezone(&tokyo);
        let mut r = result(vec![bar(t, 3000.0, 3000.0)]);
        r.meta.location = tokyo;
        let (dates, adj) = r.monthly();
        assert_eq!(dates, vec![Utc.with_ymd_and_hms(2024, 3, 1, 0, 0, 0).unwrap()]);
        assert_eq!(adj, vec![3000.0]);
    }

    #[test]
    fn monthly_keeps_the_latest_bar_of_each_month() {
        let r = result(vec![
            bar(ny(2024, 1, 1, 0), 1.0, 1.0),
            bar(ny(2024, 1, 20, 0), 2.0, 2.0),
            bar(ny(2024, 1, 10, 0), 9.0, 9.0),
            bar(ny(2024, 2, 1, 0), 3.0, 3.0),
            bar(ny(2024, 2, 1, 0), 4.0, 4.0),
        ]);
        let (dates, adj) = r.monthly();
        assert_eq!(dates.len(), 2);
        assert_eq!(adj, vec![2.0, 4.0]);
        assert!(dates[0] < dates[1]);
        assert_eq!(result(vec![]).monthly(), (vec![], vec![]));
    }

    #[test]
    fn columns() {
        let b = [bar(ny(2024, 1, 2, 0), 5.0, 4.0)];
        assert_eq!(
            (opens(&b), highs(&b), lows(&b), closes(&b)),
            (vec![5.0], vec![5.0], vec![5.0], vec![5.0])
        );
        assert_eq!((adj_closes(&b), volumes(&b)), (vec![4.0], vec![10.0]));
    }

    #[test]
    fn detects_gaps_against_the_median_interval() {
        let day = |d: u32| bar(ny(2024, 1, d, 12), 1.0, 1.0);
        let bars: Vec<Bar> = [2, 3, 4, 5, 6, 20].iter().map(|d| day(*d)).collect();
        let gaps = detect_gaps(&bars, 5.0);
        assert_eq!(gaps.len(), 1);
        assert_eq!(gaps[0].from, bars[4].time);
        assert_eq!(gaps[0].real, Duration::from_secs(14 * 86_400));
        assert_eq!(gaps[0].expected, Duration::from_secs(86_400));
        assert!(detect_gaps(&bars[..1], 5.0).is_empty());
        assert!(detect_gaps(&[bars[0].clone(), bars[0].clone()], 5.0).is_empty());
    }
}
