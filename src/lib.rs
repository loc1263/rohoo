// Cliente async minimalista para los endpoints no oficiales de Yahoo Finance (port a Rust de gohoo).
// Autor: Luis Oyanader C + Claude
// Fecha: 2026-12-17

//! # rohoo
//!
//! Cliente async minimalista para los endpoints no oficiales de Yahoo Finance:
//! lo que [`yfinance`](https://github.com/ranaroussi/yfinance) es para Python,
//! pero para Rust. Sin API key. Port a Rust de [`gohoo`](https://github.com/loc1263/gohoo).
//!
//! > **Aviso:** rohoo no está afiliada a Yahoo. Usa endpoints **no oficiales y
//! > sin documentar** que pueden cambiar o dejar de funcionar sin previo aviso, y
//! > su uso está sujeto a los términos de servicio de Yahoo. Los datos no son
//! > asesoría financiera.
//!
//! ```no_run
//! # #[cfg(all(feature = "chart", feature = "quote", feature = "indicators"))]
//! # async fn demo() -> rohoo::Result<()> {
//! use rohoo::{closes, rsi, ChartParams, Client};
//!
//! let client = Client::builder().lazy_bootstrap().build().await?;
//!
//! // Un año de velas diarias ajustadas por dividendos y splits, y un indicador.
//! let res = client.chart_range("AAPL", &ChartParams::with_range("1y", "1d")).await?;
//! let bars = res.auto_adjusted();
//! let rsi14 = rsi(&closes(&bars), 14);
//! println!("{} velas, último RSI14 {:.1}", bars.len(), rsi14[rsi14.len() - 1]);
//!
//! // Cotizaciones actuales de varios símbolos.
//! for q in client.quotes(&["AAPL", "MSFT", "BTC-USD"]).await? {
//!     println!("{} {} {}", q.symbol, q.price, q.currency);
//! }
//! # Ok(()) }
//! ```
//!
//! | Quiero…                         | Uso | Feature |
//! |---------------------------------|-----|---------|
//! | Histórico de precios (OHLCV)    | `Client::chart_range`, luego [`ChartResult::auto_adjusted`] o [`ChartResult::monthly`] | `chart` |
//! | Precios actuales de muchos      | `Client::quotes` | `quote` |
//! | Datos de la empresa (`Ticker.info`) | `Client::info` | `info` |
//! | Estados financieros             | `Client::fundamentals_timeseries` + `timeseries_points` | `timeseries` |
//! | Buscar instrumentos por criterio | `Client::screen`, `Client::screen_predefined` | `screener` |
//! | Indicadores técnicos            | `rsi`, `macd`, `sma`, `ema`, `bollinger`, `atr`, `adx`, `mfi`... o `compute_indicators` | `indicators` |
//! | Métricas de riesgo              | `returns`, `volatility`, `max_drawdown` | `indicators` |
//! | Cualquier otro endpoint         | `Client::get_json`, `Client::post_json` | `client` |
//!
//! Los errores se clasifican con `Error::is_not_found` (símbolo inexistente o
//! deslistado) y `Error::is_rate_limit` (Yahoo te está limitando).
//!
//! # Features
//!
//! Por defecto se activa todo. Para compilar solo lo que usas, desactiva los
//! defaults y elige:
//!
//! ```toml
//! # Solo indicadores técnicos sobre tus propias velas: sin red, sin TLS, sin tokio.
//! rohoo = { version = "0.1", default-features = false, features = ["indicators"] }
//!
//! # Solo históricos y cotizaciones.
//! rohoo = { version = "0.1", default-features = false, features = ["rustls-tls", "chart", "quote"] }
//! ```
//!
//! | Feature | Incluye |
//! |---------|---------|
//! | `client` | `Client`, reintentos, limitador de ritmo, hooks, `get_json`/`post_json` y el módulo `json` |
//! | `chart`, `quote`, `timeseries`, `screener` | El endpoint de su nombre (cada uno activa `client`) |
//! | `info` | `Client::info`; activa `timeseries` por el PEG trailing |
//! | `indicators` | Indicadores técnicos y métricas de riesgo; cálculo puro, sin red |
//! | `rustls-tls` (default), `native-tls` | Backend TLS de la capa de red. Sin uno de los dos, `client` solo habla http |
//!
//! Sin ningún feature quedan [`Bar`], [`ChartResult`] y las utilidades de
//! velas ([`auto_adjust`], [`closes`], [`detect_gaps`]...).

mod bars;
#[cfg(feature = "chart")]
mod chart;
#[cfg(feature = "client")]
mod client;
#[cfg(feature = "client")]
mod error;
#[cfg(feature = "client")]
mod hooks;
#[cfg(feature = "indicators")]
mod indicators;
#[cfg(feature = "info")]
mod info;
#[cfg(feature = "client")]
pub mod json;
#[cfg(feature = "client")]
mod limiter;
#[cfg(feature = "client")]
mod parallel;
#[cfg(feature = "indicators")]
mod quant;
#[cfg(feature = "quote")]
mod quote;
#[cfg(feature = "client")]
mod request;
#[cfg(feature = "client")]
mod retry;
#[cfg(feature = "screener")]
pub mod screener;
#[cfg(feature = "indicators")]
mod ta;
#[cfg(feature = "timeseries")]
mod timeseries;
#[cfg(feature = "client")]
mod transport;
#[cfg(feature = "client")]
mod util;

pub use bars::{
    adj_closes, at_midnight, auto_adjust, closes, detect_gaps, highs, lows, opens, volumes, Bar, ChartMeta,
    ChartResult, Gap,
};
#[cfg(feature = "chart")]
pub use chart::ChartParams;
#[cfg(feature = "client")]
pub use client::{Client, ClientBuilder};
#[cfg(feature = "client")]
pub use error::{Error, Result, StatusError};
#[cfg(feature = "client")]
pub use hooks::RequestEvent;
#[cfg(feature = "indicators")]
pub use indicators::{
    adx, atr, bollinger, compute_indicators, compute_indicators_columns, crossovers, ema, macd, mfi,
    mfi_skip_nan, obv, rsi, sma, stochastic, vwap, williams_r, IndicatorSet,
};
#[cfg(feature = "info")]
pub use info::{flatten_info, info_modules, InfoOptions};
#[cfg(feature = "client")]
pub use json::{as_f64, as_i64, as_string, get_path, raw_value};
#[cfg(feature = "client")]
pub use limiter::{BoxError, IntervalLimiter, Limiter};
#[cfg(feature = "client")]
pub use parallel::parallel_map;
#[cfg(feature = "indicators")]
pub use quant::{log_returns, max_drawdown, returns, volatility, Drawdown};
#[cfg(feature = "quote")]
pub use quote::{shares_outstanding, Quote, QUOTE_BATCH_SIZE};
#[cfg(feature = "client")]
pub use retry::{OnRetry, RateLimitPolicy, RetryPolicy, MAX_ATTEMPTS, RETRY_BASE_DELAY};
#[cfg(feature = "screener")]
pub use screener::{Query, ScreenParams, ScreenQuote, ScreenResult, SCREEN_MAX_SIZE};
#[cfg(feature = "indicators")]
pub use ta::{BbSignal, Cross, RsiSignal};
#[cfg(feature = "timeseries")]
pub use timeseries::{filter_period_type, latest_point, point_on, sum_last, timeseries_points, Point};
