# Changelog

## [Unreleased]

### Added
- Languages: `Lang` (English by default, Spanish, Chinese, Japanese), `ClientBuilder::lang`, `Client::lang`, `Cross::text`, `RsiSignal::text`, `BbSignal::text` and `Query::to_json_in`. Error messages and indicator signals follow the client language; README and `docs/` are available in the four languages.
- First version: async client for Yahoo Finance's unofficial endpoints.
- Cargo features to compile only what is used: `client`, `chart`, `quote`, `info`, `timeseries`, `screener`, `indicators`, `rustls-tls` (default) and `native-tls`. All are on by default except `native-tls`. With `default-features = false, features = ["indicators"]` the crate depends only on `chrono` and `chrono-tz`.
- `Client` / `ClientBuilder`: cookie + crumb session, retries with exponential backoff, a separate rate-limit budget, `Retry-After`, per-call `with_retry_policy`, `Limiter` (`IntervalLimiter`) and request hook.
- `chart_range`, `daily_bars`, `quotes` / `quotes_partial`, `quote_summary`, `info`, `fundamentals_timeseries`, `trailing_peg`, `screen`, `screen_predefined`, `get_json`, `post_json`.
- Bars: `auto_adjust`, `at_midnight`, `ChartResult::monthly`, column helpers and `detect_gaps`.
- Indicators: `sma`, `ema`, `rsi`, `macd`, `bollinger`, `atr`, `stochastic`, `williams_r`, `adx`, `obv`, `vwap`, `mfi`, `mfi_skip_nan`, `crossovers`, `compute_indicators`.
- Risk metrics: `returns`, `log_returns`, `volatility`, `max_drawdown`; and `parallel_map`.
