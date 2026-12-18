// Cliente async minimalista para los endpoints no oficiales de Yahoo Finance.
// Autor: Luis Oyanader C + Claude
// Fecha: 2026-12-17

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
mod lang;
#[cfg(feature = "client")]
mod limiter;
#[cfg(feature = "client")]
mod messages;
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
pub use lang::Lang;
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
