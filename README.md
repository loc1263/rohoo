# rohoo

English | [Español](README.es.md)

A minimalist async Rust client for Yahoo Finance's unofficial endpoints, and a port of the Go library [`gohoo`](https://github.com/loc1263/gohoo). Think of it as what [`yfinance`](https://github.com/ranaroussi/yfinance) is for Python, but for Rust: no API key, and a small dependency set (`tokio`, `reqwest`, `serde`, `chrono`).

> **Disclaimer:** rohoo is not affiliated with or endorsed by Yahoo. It uses **unofficial, undocumented** endpoints that may change or stop working without notice, and their use is subject to Yahoo's terms of service. Intended for personal and educational projects; the data is not financial advice and should be verified before being used to trade. Provided "as is" (see [LICENSE](LICENSE)).

## Installation

```toml
[dependencies]
rohoo = "0.1"
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

Requires Rust 1.88 or later.

### Feature flags

Everything is enabled by default. To compile only what you use, disable the defaults and pick features:

```toml
# Technical indicators over your own bars: no network, no TLS, no tokio.
rohoo = { version = "0.1", default-features = false, features = ["indicators"] }

# Only price history and quotes.
rohoo = { version = "0.1", default-features = false, features = ["rustls-tls", "chart", "quote"] }
```

| Feature | Enables |
|---|---|
| `client` | `Client`, retries, rate limiter, hooks, `get_json` / `post_json`, `json` module |
| `chart`, `quote`, `timeseries`, `screener` | The endpoint of that name (each enables `client`) |
| `info` | `Client::info` (enables `timeseries` for the trailing PEG) |
| `indicators` | Technical indicators and risk metrics (pure computation, no network) |
| `rustls-tls` (default), `native-tls` | TLS backend. With neither, `client` only speaks http |

## Quick start

```rust
use rohoo::{closes, rsi, ChartParams, Client};

#[tokio::main]
async fn main() -> rohoo::Result<()> {
    let client = Client::builder().lazy_bootstrap().build().await?;

    // A year of daily candles, adjusted for dividends and splits, and an indicator.
    let res = client.chart_range("AAPL", &ChartParams::with_range("1y", "1d")).await?;
    let bars = res.auto_adjusted();
    let rsi14 = rsi(&closes(&bars), 14);
    println!("{} candles, last RSI14 {:.1}", bars.len(), rsi14[rsi14.len() - 1]);

    // Current quotes for several symbols.
    for q in client.quotes(&["AAPL", "MSFT", "BTC-USD"]).await? {
        println!("{} {} {}", q.symbol, q.price, q.currency);
    }
    Ok(())
}
```

## What it does

| I want… | Use |
|---|---|
| Price history (OHLCV) | `chart_range`, then `auto_adjusted()` for adjusted prices or `monthly()` for a monthly series |
| Current prices for many symbols | `quotes` (`quotes_partial` keeps the batches that succeeded) |
| Company data (`Ticker.info` style) | `info` |
| Financial statements | `fundamentals_timeseries` + `timeseries_points` |
| Find instruments by criteria | `screen`, `screen_predefined`, and the query builder in `rohoo::screener` |
| Technical indicators | `rsi`, `macd`, `sma`, `ema`, `bollinger`, `atr`, `adx`, `mfi`... or `compute_indicators` for the whole set |
| Risk metrics | `returns`, `volatility`, `max_drawdown` |
| Many symbols at once | `parallel_map` + `ClientBuilder::limiter(IntervalLimiter::new(..))` |
| Any other Yahoo endpoint | `get_json`, `post_json` |

Stocks (`AAPL`), ETFs (`SPY`), indices (`^VIX`), currencies (`CLP=X`) and crypto (`BTC-USD`) all work the same way.

Errors are told apart with `Error::is_not_found()` (unknown or delisted symbol), `Error::is_rate_limit()` (Yahoo is throttling you) and `Error::is_unauthorized()`; `Error::status()` returns the HTTP status error when there was one.

## Differences from gohoo

- **Async.** Calls are `async fn`s on `tokio`; there is no `context.Context`, so cancel by dropping the future (or `tokio::time::timeout`). The per-call retry policy of `WithRetryPolicyContext` is `Client::with_retry_policy`, which returns a handle sharing the same session.
- **Time zones** come from `chrono-tz`, which embeds the IANA database: no extra setup on Windows.
- **Typed signals.** `IndicatorSet` uses `Option<Cross>`, `Option<RsiSignal>` and `Option<BbSignal>` instead of strings (their `Display` gives the same texts as gohoo).
- **Not ported:** the deprecated API (`Chart`, `ChartSeries`, `OHLCV`, `QuoteSummary` without context, `FirstResult`). `detect_gaps` works on `Bar`s.
- The indicators were checked against gohoo's output on the same series (`tests/golden.rs`).

## Tests

```bash
cargo test
```

No network needed: tests use a local fake Yahoo server (`wiremock`) and responses recorded from the real Yahoo (`tests/testdata/`).

## License

[MIT](LICENSE)
