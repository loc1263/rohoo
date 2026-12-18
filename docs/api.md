# rohoo reference

English | [Español](api.es.md) | [简体中文](api.zh.md) | [日本語](api.ja.md)

A guide to everything the library exposes, grouped by Cargo feature. For installation and a first example, see the [README](../README.md).

## Contents

- [Features](#features)
- [Client](#client)
- [Retries, limiter and hooks](#retries-limiter-and-hooks)
- [Price history (`chart`)](#price-history-chart)
- [Quotes (`quote`)](#quotes-quote)
- [Company data (`info`)](#company-data-info)
- [Financial statements (`timeseries`)](#financial-statements-timeseries)
- [Screener (`screener`)](#screener-screener)
- [Technical indicators (`indicators`)](#technical-indicators-indicators)
- [Risk metrics (`indicators`)](#risk-metrics-indicators)
- [Bar utilities](#bar-utilities)
- [Custom endpoints and JSON helpers (`client`)](#custom-endpoints-and-json-helpers-client)
- [Concurrency](#concurrency)
- [Languages](#languages)
- [Errors](#errors)

## Features

Everything is enabled by default except `native-tls`. Each endpoint is an independent feature that enables `client`.

| Feature | Enables | Depends on |
|---|---|---|
| `client` | `Client`, `ClientBuilder`, retries, limiter, hooks, `parallel_map`, `get_json`/`post_json`, `json` module, `Error` | `reqwest`, `tokio`, `serde`, `serde_json`, `url`, `rand`, `futures-util`, `percent-encoding`, `thiserror` |
| `chart` | `chart_range`, `daily_bars`, `ChartParams` | `client` |
| `quote` | `quotes`, `quotes_partial`, `Quote` | `client` |
| `timeseries` | `fundamentals_timeseries`, `trailing_peg`, `Point` helpers | `client` |
| `info` | `quote_summary`, `info`, `flatten_info`, `InfoOptions` | `timeseries` |
| `screener` | `screen`, `screen_predefined`, query builder | `client` |
| `indicators` | Technical indicators and risk metrics | nothing (only `chrono`) |
| `rustls-tls` (default) | TLS through `rustls` | `client` |
| `native-tls` | The operating system's TLS | `client` |

With no feature at all you still get `Bar`, `ChartMeta`, `ChartResult`, `Lang` and the bar utilities, which depend only on `chrono` and `chrono-tz`.

Without `rustls-tls` or `native-tls` the client only speaks http, and Yahoo requires https.

```toml
# Only indicators over your own bars.
rohoo = { version = "0.1", default-features = false, features = ["indicators"] }

# Price history and quotes, nothing else.
rohoo = { version = "0.1", default-features = false, features = ["rustls-tls", "chart", "quote"] }
```

## Client

`Client` holds the Yahoo session (cookie and *crumb*). It is cheap to clone, shares the session and is safe across tasks: one per process is enough.

```rust
let client = Client::new().await?;
let client = Client::builder().lazy_bootstrap().build().await?;
```

`ClientBuilder` options:

| Method | Effect |
|---|---|
| `http_client(reqwest::Client)` | Use your own HTTP client; it must be created with `cookie_store(true)` |
| `base_url(url)` | Change the host (default `https://query2.finance.yahoo.com`), e.g. to `query1` or a test server |
| `consent_url(url)` | Change the URL that sets the session cookie (default `https://fc.yahoo.com`) |
| `user_agent(ua)` | Change the `User-Agent` |
| `retry_policy(RetryPolicy)` | Replace the retry policy |
| `lang(Lang)` | Language of the error messages this client generates (default English) |
| `lazy_bootstrap()` | `build` makes no requests: the cookie and crumb are fetched the first time an endpoint needs them, or after an HTTP 401. Chart never needs them |
| `limiter(impl Limiter)` | Wait before every HTTP request |
| `request_hook(f)` | Call `f` after every HTTP request |
| `build()` | Create the client; unless `lazy_bootstrap` is set, it first fetches the cookie and crumb |

`client.with_retry_policy(p)` returns a client that shares the session but uses a different policy: for example patient retries in a batch process and no long waits inside a web request.

## Retries, limiter and hooks

### `RetryPolicy`

Applies to network errors, HTTP 429 and 5xx. An HTTP 401 renews the crumb and uses up one attempt. A `max_attempts` of 0 and a zero `base_delay` take the defaults; the other fields are taken as given, so to change just one start from `RetryPolicy::default()`.

| Field | Meaning | Default |
|---|---|---|
| `max_attempts` | Total attempts (1 = no retries) | 4 (`MAX_ATTEMPTS`) |
| `base_delay` | Wait before the first retry; doubles each time | 200 ms (`RETRY_BASE_DELAY`) |
| `max_delay` | Cap on each wait, including `Retry-After`; zero = no cap | no cap |
| `jitter` | Adds a random fraction up to `jitter × wait` (0 to 1) | 0 |
| `retry_rate_limit` | Retry 429s; with `false` they are returned immediately | `true` |
| `honor_retry_after` | Wait at least the `Retry-After` header | `false` |
| `on_retry` | `OnRetry`: called before each wait with the attempt, the error and the wait | `None` |
| `rate_limit` | If `Some`, rate limits get their own budget and backoff | `None` |

### `RateLimitPolicy`

Backoff dedicated to rate limits: before retry `n` it waits `min(base_delay·2^(n-1), max_delay) + U(0, jitter)`, and at least `Retry-After` if `honor_retry_after`.

| Field | Meaning |
|---|---|
| `max_retries` | How many times to retry; 0 = return immediately |
| `base_delay`, `max_delay`, `jitter` | As in `RetryPolicy`, but `jitter` is a `Duration` |
| `honor_retry_after` | Wait at least `Retry-After` (this value is not capped) |

### `Limiter` and `IntervalLimiter`

A `Limiter` decides when the next request may go out. Any closure `Fn() -> impl Future<Output = Result<(), BoxError>>` qualifies; if it returns an error the call ends without retrying.

`IntervalLimiter::new(gap)` lets through at most one request every `gap`, in arrival order, and can be shared between clients. `Duration::from_millis(40)` is about 25 requests per second.

```rust
let client = Client::builder()
    .limiter(IntervalLimiter::new(Duration::from_millis(40)))
    .build()
    .await?;
```

### `request_hook` and `RequestEvent`

The hook receives a `RequestEvent` for every finished request (including retries, bootstrap and crumb renewals). It must be fast and thread-safe.

| Field | Content |
|---|---|
| `method` | `"GET"` or `"POST"` |
| `endpoint` | `"chart"`, `"quoteSummary"`, `"fundamentals"`, `"quote"`, `"screener"`, `"getcrumb"`, `"consent"` or `"other"` |
| `symbol` | The request's ticker (comma-separated list for `quote`; the id for a predefined screener) |
| `url` | Requested URL, without the crumb |
| `attempt` | Attempt number within the call (1 = the first) |
| `status_code` | HTTP status, or 0 if there was no response |
| `duration` | How long the request took, excluding the limiter wait |
| `error` | `Option<&Error>`; `None` when it answered 200 |

## Price history (`chart`)

```rust
let res = client.chart_range("AAPL", &ChartParams::with_range("1y", "1d")).await?;
let bars = res.auto_adjusted();
```

`ChartParams`:

| Field | Meaning |
|---|---|
| `range` | Yahoo relative range (`"1mo"`, `"5y"`, `"max"`...) |
| `start`, `end` | Period by dates; empty `end` = now. Mutually exclusive with `range`; `end` requires `start` and must be later |
| `interval` | Granularity (`"1d"`, `"1wk"`, `"1mo"`...); default `"1d"` |
| `events` | Yahoo's `events` parameter; default `"div,splits"` |

Constructors: `ChartParams::with_range("1y", "1d")` and `ChartParams::between(start, end, "1d")`. Invalid parameters are caught before touching the network and return `Error::InvalidParams`.

`ChartResult`:

- `meta`: a `ChartMeta` with `symbol`, `currency`, `instrument_type`, `exchange_timezone_name` and `location` (the exchange's `Tz`, UTC if unknown).
- `bars`: `Vec<Bar>` in chronological order.
- `dividends` and `splits`: maps `YYYY-MM-DD` → amount or numerator/denominator ratio.
- `auto_adjusted()`: the bars adjusted for dividends and splits.
- `monthly()`: one observation per calendar month of the exchange, dated day 1 at midnight UTC, with `adj_close` as the value.

`Bar` has `time` (a `DateTime<Tz>` in the exchange's zone), `open`, `high`, `low`, `close`, `adj_close` and `volume`. If the response carries `adjclose`, a bar is dropped when its `adj_close` is null; if not, `adj_close` = `close` and bars with a null `close` are dropped. Any other null field becomes `NaN`, never 0.

`client.daily_bars(ticker, start, end)` downloads daily bars from `start` (inclusive) to `end` (exclusive), already adjusted and with the time moved to the exchange's midnight. If Yahoo returns no bars, the error satisfies `is_not_found()`.

## Quotes (`quote`)

```rust
let quotes = client.quotes(&["AAPL", "MSFT", "BTC-USD"]).await?;
```

- `quotes(symbols)` requests in batches of `QUOTE_BATCH_SIZE` (100), one after another. Empty and repeated symbols are dropped; symbols Yahoo does not know are simply absent (not an error). The order is Yahoo's: to look one up, index by `Quote::symbol`.
- `quotes_partial(symbols)` returns `(Vec<Quote>, Option<Error>)`: if a batch fails it keeps what earlier batches returned.

`Quote` carries `symbol`, `short_name`, `long_name`, `quote_type`, `exchange`, `full_exchange_name`, `currency`, `market_state`, `price`, `previous_close`, `change`, `change_percent` (as a percentage), `open`, `day_high`, `day_low`, `volume`, `market_cap` and `time` (`Option<DateTime<Tz>>`). Numeric fields are zero when Yahoo does not send them. `raw` keeps every field as received.

`Quote::shares()` and `shares_outstanding(&map)` return the shares outstanding (`sharesOutstanding`, or `impliedSharesOutstanding` if missing), or 0 if Yahoo reports neither.

## Company data (`info`)

```rust
let opts = InfoOptions::default().percent_yield().trailing_peg();
let info = client.info("AAPL", &opts).await?;
let pe = info.get("trailingPE").and_then(rohoo::as_f64);
```

`info` requests `quoteSummary` and returns a flat key → value map, without the `{raw, fmt}` wrapper and without nulls. If a key appears in several modules the first one wins, following the order of `info_modules()`.

`InfoOptions`:

| Method | Effect |
|---|---|
| `modules(iter)` | Change the requested modules and their priority (first wins) |
| `percent_yield()` | `dividendYield` as a percentage (2.79 instead of 0.0279); falls back to `yield` when missing |
| `trailing_peg()` | Add `trailingPegRatio` with one extra request; if it fails the key is not added and `info` does not fail |

Other functions:

- `client.quote_summary(ticker, modules)`: returns the module → content map without flattening it.
- `flatten_info(&map, &opts)`: flatten a `quote_summary` result without touching the network.
- `info_modules()`: the default module list, in priority order. `summaryDetail` goes first because some `defaultKeyStatistics` fields come corrupted for certain stocks.

## Financial statements (`timeseries`)

```rust
let data = client.fundamentals_timeseries("AAPL", &["quarterlyTotalRevenue"]).await?;
let points = timeseries_points(&data, "quarterlyTotalRevenue");
let ttm = sum_last(&points, 4);
```

`fundamentals_timeseries(ticker, types)` returns Yahoo's response as is (last 6 years). To extract a series:

| Function | Result |
|---|---|
| `timeseries_points(&data, typ)` | `Vec<Point>`, newest first, without observations missing a date or value |
| `latest_point(&points)` | The most recent observation |
| `point_on(&points, "2024-09-30")` | The observation for that date (`asOfDate`) |
| `filter_period_type(&points, "3M")` | Only that period type (`"3M"`, `"12M"`, `"TTM"`...) |
| `sum_last(&points, n)` | Sum of the `n` most recent; with quarterly data and `n` = 4 it gives the trailing 12 months |

`Point` has `date`, `period_type`, `currency` and `value`.

`client.trailing_peg(ticker)` returns the latest `trailingPegRatio` as an `Option<f64>`.

## Screener (`screener`)

```rust
use rohoo::screener::{and, eq, gte, is_in};

let query = and([eq("region", "us"), gte("intradaymarketcap", 1e11), is_in("exchange", ["NMS", "NYQ"])]);
let page = client.screen(&ScreenParams { query, size: 50, ..Default::default() }).await?;
for q in &page.quotes {
    println!("{} {}", q.symbol, q.market_cap);
}
```

Condition builders: `eq`, `gt`, `lt`, `gte`, `lte`, `btwn(field, lo, hi)`, `is_in(field, values)` (built as an `or` of `eq`), `and` and `or`. With a single condition, `and` and `or` return it unchanged; with none, an empty `Query`, which `screen` rejects. `Query::to_json()` serializes to the screener's format and fails if any query, nested or not, is empty.

`ScreenParams`:

| Field | Meaning |
|---|---|
| `query` | The condition; required |
| `quote_type` | `"EQUITY"` (default), `"ETF"`, `"MUTUALFUND"`... |
| `offset` | First result to return, for paging |
| `size` | Page size: 0 = 25, maximum `SCREEN_MAX_SIZE` (250) |
| `sort_field` | Sort field; empty = `"ticker"`. Must exist for the `quote_type` |
| `sort_asc` | Ascending order; descending by default |

`ScreenResult` carries `start` (the page's offset), `count`, `total` and `quotes: Vec<ScreenQuote>`. A valid query with no matches returns `total` 0, not an error. `ScreenQuote` has `symbol`, `short_name`, `long_name`, `quote_type`, `exchange`, `full_exchange_name`, `region`, `currency`, `market_cap`, `price` and `raw`.

`client.screen_predefined(id, offset, size)` runs one of Yahoo's saved screens (for example `"day_gainers"`).

## Technical indicators (`indicators`)

Pure computation over `&[f64]`; no network needed. Windows without enough history are `NaN`. Functions taking several columns return `None` if their lengths differ.

| Function | Result |
|---|---|
| `sma(values, period)` | Simple moving average |
| `ema(values, period)` | Exponential moving average, seeded with the SMA |
| `rsi(closes, period)` | RSI with Wilder smoothing |
| `macd(closes, fast, slow, signal)` | `(macd, signal, histogram)` |
| `bollinger(closes, period, std_dev)` | `(upper, middle, lower)` |
| `atr(h, l, c, period)` | ATR |
| `stochastic(h, l, c, k, d)` | `(%K, %D)` |
| `williams_r(h, l, c, period)` | Williams %R |
| `adx(h, l, c, period)` | ADX |
| `obv(c, volumes)` | OBV |
| `vwap(h, l, c, volumes)` | VWAP anchored at the start of the series |
| `mfi(h, l, c, volumes, period)` | MFI; a window with a missing value is `NaN` |
| `mfi_skip_nan(...)` | MFI that ignores incomplete bars |
| `crossovers(fast, slow)` | `Vec<i8>`: 1 when the fast line crosses up, -1 down, 0 no cross |

`compute_indicators(&bars)` computes the standard set for each bar and returns a `Vec<IndicatorSet>` aligned by index with the input. `compute_indicators_columns(h, l, c, v)` does the same from already extracted columns. Both use prices as given; for adjusted prices, call `auto_adjust(&bars)` first.

`IndicatorSet` holds `sma20`, `ema12`, `ema26`, `rsi14`, `macd`, `macd_signal`, `macd_hist`, `bb_upper`, `bb_middle`, `bb_lower`, `obv`, `volume_sma20`, `atr14`, `stoch_k`, `stoch_d`, `williams_r14`, `vwap` and `adx14`, plus three optional signals:

| Field | Type | Values |
|---|---|---|
| `cross_signal` | `Option<Cross>` | `Golden` (SMA20 crosses above EMA26), `Death` (below) |
| `rsi_signal` | `Option<RsiSignal>` | `Overbought` (RSI14 >= 70), `Oversold` (<= 30) |
| `bb_signal` | `Option<BbSignal>` | `AboveUpper`, `BelowLower` |

## Risk metrics (`indicators`)

| Function | Result |
|---|---|
| `returns(values)` | Simple returns `v[i]/v[i-1] - 1`; the first is `NaN` |
| `log_returns(values)` | Log returns, with the same `NaN` rules |
| `volatility(returns, periods_per_year)` | Annualized sample standard deviation (252 daily, 52 weekly, 12 monthly; 1 to not annualize) |
| `max_drawdown(values)` | `Drawdown { depth, peak, trough }`: depth as a fraction <= 0 and the indices of the peak and the trough |

## Bar utilities

Available with no feature enabled.

| Function | Result |
|---|---|
| `auto_adjust(&bars)` | Copy adjusted for dividends and splits (`close` = `adj_close`; open, high and low scaled by the same factor) |
| `at_midnight(&bars)` | Copy with each `time` moved to the midnight of its day (`Bar::date`); do not use with intraday bars |
| `opens`, `highs`, `lows`, `closes`, `adj_closes`, `volumes` | Extract a column as `Vec<f64>` |
| `detect_gaps(&bars, factor)` | `Vec<Gap>` with the gaps larger than `factor` times the series' expected interval |

`Gap` has `from`, `to`, `expected` and `real`.

## Custom endpoints and JSON helpers (`client`)

For any endpoint the library does not cover:

```rust
let body = client.get_json("/v7/finance/quote", &[("symbols", "AAPL")]).await?;
let body = client.post_json("/v1/finance/screener", &[], Some(&payload)).await?;
```

`path` is relative to the client's host (`base_url`) or an absolute URL. Both use the session, the retries and the crumb renewal, add the crumb to the query for you and return the body as `Vec<u8>`.

The `json` module helps walk Yahoo's dynamic JSON: `raw_value` (strips the `{raw, fmt}` wrapper), `get_path(&value, &["a", "b"])`, `as_f64`, `as_i64`, `as_string` and `epoch_to_date`.

## Concurrency

```rust
let results = parallel_map(symbols, 8, |s| {
    let client = client.clone();
    async move { client.chart_range(&s, &ChartParams::with_range("1y", "1d")).await }
})
.await;
```

`parallel_map(items, workers, f)` runs `f` over each item with up to `workers` in flight and returns the results in the same order as `items`. A `workers` of 0 is treated as 1. The real request rate is set by `ClientBuilder::limiter`, not by `workers`. Cancelling the future cancels the items in progress and does not start the pending ones.

## Languages

`Lang` selects the language of the texts the library produces: `En` (default), `Es`, `Zh` and `Ja`.

```rust
let client = Client::builder().lang(Lang::Zh).build().await?;
assert_eq!(client.lang(), Lang::Zh);
```

| Item | Behavior |
|---|---|
| `ClientBuilder::lang(lang)` | Error messages generated by that client (invalid parameters, parse failures, Yahoo API errors, exhausted retries) come in `lang` |
| `Client::lang()` | The language the client was built with |
| `Lang::from_tag("zh-CN")`, `"ja".parse::<Lang>()` | Parse a language tag; region and case are ignored. `Lang::tag()` returns `"en"`, `"es"`, `"zh"` or `"ja"`; `Lang::ALL` lists the four |
| `Cross::text(lang)`, `RsiSignal::text(lang)`, `BbSignal::text(lang)` | Signal text in `lang`; `Display` is always English |
| `Query::to_json_in(lang)` | Like `to_json`, with the error in `lang`; `to_json` and `Display` use English |

Not translated: the code and description Yahoo sends inside its own errors, `reqwest` errors, the HTTP status line (`HTTP 404 <url>: <body>`) and internal messages meant for developers. `Lang` is available with no feature enabled.

## Errors

Every network method returns `rohoo::Result<T>`. The error text is not part of the API: to classify errors use the methods below, which look through wrapped errors.

| Method | Means |
|---|---|
| `is_not_found()` | Unknown resource or symbol (HTTP 404 or Yahoo's "Not Found") |
| `is_rate_limit()` | Yahoo is throttling (HTTP 429 or "Too Many Requests", even with status 200) |
| `is_unauthorized()` | An HTTP 401 that persisted after renewing the crumb |
| `status()` | The `StatusError` (code, URL, first 300 bytes of the body and `retry_after`), if there was a non-200 HTTP response |

`Error` variants: `Status`, `Network`, `NotFound`, `RateLimit`, `Api`, `Parse`, `InvalidParams`, `EmptyScreen`, `Limiter`, `Context`, `Exhausted` (`max_attempts` used up) and `RateLimitExhausted` (`max_retries` used up); the last two carry the `lang` of the client that produced them.

Cancellation: calls are `async fn`s; cancel them by dropping the future or with `tokio::time::timeout`.
