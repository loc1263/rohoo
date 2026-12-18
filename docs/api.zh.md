# rohoo 参考文档

[English](api.md) | [Español](api.es.md) | 简体中文 | [日本語](api.ja.md)

按 Cargo feature 分组，介绍本库提供的全部内容。安装方法和第一个示例见 [README](../README.zh.md)。

## 目录

- [Features](#features)
- [客户端](#客户端)
- [重试、限速器与 hooks](#重试限速器与-hooks)
- [历史价格（`chart`）](#历史价格chart)
- [报价（`quote`）](#报价quote)
- [公司数据（`info`）](#公司数据info)
- [财务报表（`timeseries`）](#财务报表timeseries)
- [筛选器（`screener`）](#筛选器screener)
- [技术指标（`indicators`）](#技术指标indicators)
- [风险指标（`indicators`）](#风险指标indicators)
- [K 线工具](#k-线工具)
- [自定义接口与 JSON 工具（`client`）](#自定义接口与-json-工具client)
- [并发](#并发)
- [语言](#语言)
- [错误](#错误)

## Features

除 `native-tls` 外，默认全部启用。每个接口都是独立的 feature，并会启用 `client`。

| Feature | 启用的内容 | 依赖 |
|---|---|---|
| `client` | `Client`、`ClientBuilder`、重试、限速器、hooks、`parallel_map`、`get_json`/`post_json`、`json` 模块、`Error` | `reqwest`、`tokio`、`serde`、`serde_json`、`url`、`rand`、`futures-util`、`percent-encoding`、`thiserror` |
| `chart` | `chart_range`、`daily_bars`、`ChartParams` | `client` |
| `quote` | `quotes`、`quotes_partial`、`Quote` | `client` |
| `timeseries` | `fundamentals_timeseries`、`trailing_peg`、`Point` 工具函数 | `client` |
| `info` | `quote_summary`、`info`、`flatten_info`、`InfoOptions` | `timeseries` |
| `screener` | `screen`、`screen_predefined`、查询构造器 | `client` |
| `indicators` | 技术指标与风险指标 | 无（仅 `chrono`） |
| `rustls-tls`（默认） | 通过 `rustls` 提供 TLS | `client` |
| `native-tls` | 操作系统自带的 TLS | `client` |

即使不启用任何 feature，仍可使用 `Bar`、`ChartMeta`、`ChartResult`、`Lang` 和 K 线工具，它们只依赖 `chrono` 和 `chrono-tz`。

如果既不启用 `rustls-tls` 也不启用 `native-tls`，客户端只能使用 http，而 Yahoo 要求 https。

```toml
# 只对自己的 K 线数据计算指标。
rohoo = { version = "0.1", default-features = false, features = ["indicators"] }

# 只要历史行情和报价，其余都不要。
rohoo = { version = "0.1", default-features = false, features = ["rustls-tls", "chart", "quote"] }
```

## 客户端

`Client` 持有与 Yahoo 的会话（cookie 和 *crumb*）。克隆成本很低，共享同一会话，并且可以安全地跨任务使用：每个进程一个就够了。

```rust
let client = Client::new().await?;
let client = Client::builder().lazy_bootstrap().build().await?;
```

`ClientBuilder` 的选项：

| 方法 | 作用 |
|---|---|
| `http_client(reqwest::Client)` | 使用自己的 HTTP 客户端；必须以 `cookie_store(true)` 创建 |
| `base_url(url)` | 更换主机（默认 `https://query2.finance.yahoo.com`），例如改为 `query1` 或测试服务器 |
| `consent_url(url)` | 更换用于设置会话 cookie 的 URL（默认 `https://fc.yahoo.com`） |
| `user_agent(ua)` | 更换 `User-Agent` |
| `retry_policy(RetryPolicy)` | 替换重试策略 |
| `lang(Lang)` | 设置该客户端生成的错误信息所用的语言（默认英语） |
| `lazy_bootstrap()` | `build` 不发出任何请求：cookie 和 crumb 会在某个接口第一次需要它们时、或收到 HTTP 401 后再获取。chart 从不需要它们 |
| `limiter(impl Limiter)` | 在每个 HTTP 请求之前等待 |
| `request_hook(f)` | 在每个 HTTP 请求之后调用 `f` |
| `build()` | 创建客户端；除非设置了 `lazy_bootstrap`，否则会先获取 cookie 和 crumb |

`client.with_retry_policy(p)` 返回一个共享会话、但使用另一套策略的客户端：例如在批处理进程中耐心重试，而在 Web 请求内部不做长时间等待。

## 重试、限速器与 hooks

### `RetryPolicy`

适用于网络错误、HTTP 429 和 5xx。HTTP 401 会刷新 crumb 并消耗一次尝试。`max_attempts` 为 0 且 `base_delay` 为零时，使用默认值；其他字段按给定值处理，所以只想改一项时，请从 `RetryPolicy::default()` 开始。

| 字段 | 含义 | 默认值 |
|---|---|---|
| `max_attempts` | 总尝试次数（1 = 不重试） | 4（`MAX_ATTEMPTS`） |
| `base_delay` | 第一次重试前的等待时间；每次翻倍 | 200 ms（`RETRY_BASE_DELAY`） |
| `max_delay` | 每次等待的上限，包括 `Retry-After`；零 = 不设上限 | 无上限 |
| `jitter` | 额外增加最多 `jitter × 等待时间` 的随机比例（0 到 1） | 0 |
| `retry_rate_limit` | 是否重试 429；为 `false` 时立即返回 | `true` |
| `honor_retry_after` | 至少等待 `Retry-After` 头所指示的时间 | `false` |
| `on_retry` | `OnRetry`：每次等待之前调用，参数为第几次尝试、错误和等待时间 | `None` |
| `rate_limit` | 为 `Some` 时，限流错误使用独立的预算和退避策略 | `None` |

### `RateLimitPolicy`

专用于限流的退避策略：第 `n` 次重试之前等待 `min(base_delay·2^(n-1), max_delay) + U(0, jitter)`；若 `honor_retry_after`，则至少等待 `Retry-After`。

| 字段 | 含义 |
|---|---|
| `max_retries` | 重试次数；0 = 立即返回 |
| `base_delay`、`max_delay`、`jitter` | 与 `RetryPolicy` 相同，但 `jitter` 是 `Duration` |
| `honor_retry_after` | 至少等待 `Retry-After`（该值不受上限约束） |

### `Limiter` 与 `IntervalLimiter`

`Limiter` 决定下一个请求何时可以发出。任何形如 `Fn() -> impl Future<Output = Result<(), BoxError>>` 的闭包都符合要求；如果它返回错误，本次调用会结束且不再重试。

`IntervalLimiter::new(gap)` 每隔 `gap` 最多放行一个请求，按到达顺序处理，并且可以在多个客户端之间共享。`Duration::from_millis(40)` 约为每秒 25 个请求。

```rust
let client = Client::builder()
    .limiter(IntervalLimiter::new(Duration::from_millis(40)))
    .build()
    .await?;
```

### `request_hook` 与 `RequestEvent`

每个完成的请求（包括重试、bootstrap 和 crumb 刷新）都会向 hook 传入一个 `RequestEvent`。它必须足够快，并且线程安全。

| 字段 | 内容 |
|---|---|
| `method` | `"GET"` 或 `"POST"` |
| `endpoint` | `"chart"`、`"quoteSummary"`、`"fundamentals"`、`"quote"`、`"screener"`、`"getcrumb"`、`"consent"` 或 `"other"` |
| `symbol` | 请求的代码（`quote` 为逗号分隔的列表；预定义 screener 为其 id） |
| `url` | 请求的 URL，不含 crumb |
| `attempt` | 本次调用中的第几次尝试（1 = 第一次） |
| `status_code` | HTTP 状态码；没有响应时为 0 |
| `duration` | 请求耗时，不含限速器的等待 |
| `error` | `Option<&Error>`；响应 200 时为 `None` |

## 历史价格（`chart`）

```rust
let res = client.chart_range("AAPL", &ChartParams::with_range("1y", "1d")).await?;
let bars = res.auto_adjusted();
```

`ChartParams`：

| 字段 | 含义 |
|---|---|
| `range` | Yahoo 的相对区间（`"1mo"`、`"5y"`、`"max"`……） |
| `start`、`end` | 按日期指定区间；`end` 为空 = 现在。与 `range` 互斥；`end` 需要 `start`，且必须晚于 `start` |
| `interval` | 粒度（`"1d"`、`"1wk"`、`"1mo"`……）；默认 `"1d"` |
| `events` | Yahoo 的 `events` 参数；默认 `"div,splits"` |

构造函数：`ChartParams::with_range("1y", "1d")` 和 `ChartParams::between(start, end, "1d")`。无效参数会在访问网络之前被发现，并返回 `Error::InvalidParams`。

`ChartResult`：

- `meta`：`ChartMeta`，包含 `symbol`、`currency`、`instrument_type`、`exchange_timezone_name` 和 `location`（交易所的 `Tz`，无法识别时为 UTC）。
- `bars`：按时间顺序排列的 `Vec<Bar>`。
- `dividends` 和 `splits`：`YYYY-MM-DD` → 金额，或分子/分母比值的映射。
- `auto_adjusted()`：按分红和拆股复权后的 K 线。
- `monthly()`：按交易所的自然月，每月一个观测值，日期为 UTC 当月 1 日零点，取值为 `adj_close`。

`Bar` 包含 `time`（交易所时区的 `DateTime<Tz>`）、`open`、`high`、`low`、`close`、`adj_close` 和 `volume`。如果响应带有 `adjclose`，`adj_close` 为空的 K 线会被丢弃；如果没有，则 `adj_close` = `close`，并丢弃 `close` 为空的 K 线。其他任何为空的字段都会变成 `NaN`，绝不会是 0。

`client.daily_bars(ticker, start, end)` 下载从 `start`（含）到 `end`（不含）的日 K 线，已复权，并把时间调整为交易所当天的零点。如果 Yahoo 没有返回任何 K 线，错误满足 `is_not_found()`。

## 报价（`quote`）

```rust
let quotes = client.quotes(&["AAPL", "MSFT", "BTC-USD"]).await?;
```

- `quotes(symbols)` 按 `QUOTE_BATCH_SIZE`（100）分批、依次请求。空代码和重复代码会被丢弃；Yahoo 不认识的代码只是不出现在结果中（不算错误）。顺序与 Yahoo 返回的一致：要按代码查找，请用 `Quote::symbol` 建立索引。
- `quotes_partial(symbols)` 返回 `(Vec<Quote>, Option<Error>)`：某一批失败时，保留之前各批已取得的结果。

`Quote` 包含 `symbol`、`short_name`、`long_name`、`quote_type`、`exchange`、`full_exchange_name`、`currency`、`market_state`、`price`、`previous_close`、`change`、`change_percent`（百分比）、`open`、`day_high`、`day_low`、`volume`、`market_cap` 和 `time`（`Option<DateTime<Tz>>`）。Yahoo 未提供时，数值字段为零。`raw` 保留所有原始字段。

`Quote::shares()` 和 `shares_outstanding(&map)` 返回流通股数（`sharesOutstanding`；缺失时用 `impliedSharesOutstanding`），Yahoo 两者都不提供时为 0。

## 公司数据（`info`）

```rust
let opts = InfoOptions::default().percent_yield().trailing_peg();
let info = client.info("AAPL", &opts).await?;
let pe = info.get("trailingPE").and_then(rohoo::as_f64);
```

`info` 请求 `quoteSummary`，返回扁平的“键 → 值”映射，去掉了 `{raw, fmt}` 包装，也不含空值。如果同一个键出现在多个模块中，按 `info_modules()` 的顺序，先出现的优先。

`InfoOptions`：

| 方法 | 作用 |
|---|---|
| `modules(iter)` | 更改请求的模块及其优先级（先出现的优先） |
| `percent_yield()` | `dividendYield` 以百分比表示（2.79 而不是 0.0279）；缺失时回退到 `yield` |
| `trailing_peg()` | 多发一次请求以加入 `trailingPegRatio`；如果失败，则不添加该键，`info` 也不会失败 |

其他函数：

- `client.quote_summary(ticker, modules)`：返回未扁平化的“模块 → 内容”映射。
- `flatten_info(&map, &opts)`：不访问网络，直接把 `quote_summary` 的结果扁平化。
- `info_modules()`：默认的模块列表，按优先级排序。`summaryDetail` 排在最前，因为个别股票的 `defaultKeyStatistics` 部分字段数据有误。

## 财务报表（`timeseries`）

```rust
let data = client.fundamentals_timeseries("AAPL", &["quarterlyTotalRevenue"]).await?;
let points = timeseries_points(&data, "quarterlyTotalRevenue");
let ttm = sum_last(&points, 4);
```

`fundamentals_timeseries(ticker, types)` 原样返回 Yahoo 的响应（最近 6 年）。提取某个序列：

| 函数 | 结果 |
|---|---|
| `timeseries_points(&data, typ)` | `Vec<Point>`，最新的在前，不含缺少日期或数值的观测 |
| `latest_point(&points)` | 最新的观测值 |
| `point_on(&points, "2024-09-30")` | 该日期（`asOfDate`）的观测值 |
| `filter_period_type(&points, "3M")` | 仅保留该周期类型（`"3M"`、`"12M"`、`"TTM"`……） |
| `sum_last(&points, n)` | 最近 `n` 个观测值之和；用季度数据且 `n` = 4 时，得到近 12 个月合计 |

`Point` 包含 `date`、`period_type`、`currency` 和 `value`。

`client.trailing_peg(ticker)` 以 `Option<f64>` 返回最新的 `trailingPegRatio`。

## 筛选器（`screener`）

```rust
use rohoo::screener::{and, eq, gte, is_in};

let query = and([eq("region", "us"), gte("intradaymarketcap", 1e11), is_in("exchange", ["NMS", "NYQ"])]);
let page = client.screen(&ScreenParams { query, size: 50, ..Default::default() }).await?;
for q in &page.quotes {
    println!("{} {}", q.symbol, q.market_cap);
}
```

条件构造函数：`eq`、`gt`、`lt`、`gte`、`lte`、`btwn(字段, 下限, 上限)`、`is_in(字段, 值列表)`（构造为 `eq` 的 `or`）、`and` 和 `or`。只有一个条件时，`and` 和 `or` 原样返回该条件；没有条件时返回空的 `Query`，`screen` 会拒绝它。`Query::to_json()` 序列化为 screener 的格式，只要有任何空查询（无论是否嵌套）就会失败。

`ScreenParams`：

| 字段 | 含义 |
|---|---|
| `query` | 条件；必填 |
| `quote_type` | `"EQUITY"`（默认）、`"ETF"`、`"MUTUALFUND"`…… |
| `offset` | 要返回的第一条结果，用于分页 |
| `size` | 每页大小：0 = 25，最大 `SCREEN_MAX_SIZE`（250） |
| `sort_field` | 排序字段；为空 = `"ticker"`。必须适用于该 `quote_type` |
| `sort_asc` | 升序；默认降序 |

`ScreenResult` 包含 `start`（该页的偏移量）、`count`、`total` 和 `quotes: Vec<ScreenQuote>`。有效查询但没有匹配时，返回 `total` 为 0，而不是错误。`ScreenQuote` 包含 `symbol`、`short_name`、`long_name`、`quote_type`、`exchange`、`full_exchange_name`、`region`、`currency`、`market_cap`、`price` 和 `raw`。

`client.screen_predefined(id, offset, size)` 运行 Yahoo 保存好的筛选（例如 `"day_gainers"`）。

## 技术指标（`indicators`）

基于 `&[f64]` 的纯计算，无需网络。历史数据不足的窗口为 `NaN`。接收多列数据的函数在各列长度不一致时返回 `None`。

| 函数 | 结果 |
|---|---|
| `sma(values, period)` | 简单移动平均 |
| `ema(values, period)` | 指数移动平均，以 SMA 为初值 |
| `rsi(closes, period)` | 采用 Wilder 平滑的 RSI |
| `macd(closes, fast, slow, signal)` | `(macd, signal, histogram)` |
| `bollinger(closes, period, std_dev)` | `(上轨, 中轨, 下轨)` |
| `atr(h, l, c, period)` | ATR |
| `stochastic(h, l, c, k, d)` | `(%K, %D)` |
| `williams_r(h, l, c, period)` | 威廉指标 %R |
| `adx(h, l, c, period)` | ADX |
| `obv(c, volumes)` | OBV |
| `vwap(h, l, c, volumes)` | 以序列起点为锚的 VWAP |
| `mfi(h, l, c, volumes, period)` | MFI；窗口内有缺失值则为 `NaN` |
| `mfi_skip_nan(...)` | 忽略不完整 K 线的 MFI |
| `crossovers(fast, slow)` | `Vec<i8>`：快线上穿为 1，下穿为 -1，无交叉为 0 |

`compute_indicators(&bars)` 为每根 K 线计算标准指标集，返回与输入按索引对齐的 `Vec<IndicatorSet>`。`compute_indicators_columns(h, l, c, v)` 对已提取的列做同样的计算。两者都按原样使用价格；如需复权价格，请先调用 `auto_adjust(&bars)`。

`IndicatorSet` 包含 `sma20`、`ema12`、`ema26`、`rsi14`、`macd`、`macd_signal`、`macd_hist`、`bb_upper`、`bb_middle`、`bb_lower`、`obv`、`volume_sma20`、`atr14`、`stoch_k`、`stoch_d`、`williams_r14`、`vwap` 和 `adx14`，外加三个可选信号：

| 字段 | 类型 | 取值 |
|---|---|---|
| `cross_signal` | `Option<Cross>` | `Golden`（SMA20 上穿 EMA26）、`Death`（下穿） |
| `rsi_signal` | `Option<RsiSignal>` | `Overbought`（RSI14 >= 70）、`Oversold`（<= 30） |
| `bb_signal` | `Option<BbSignal>` | `AboveUpper`、`BelowLower` |

## 风险指标（`indicators`）

| 函数 | 结果 |
|---|---|
| `returns(values)` | 简单收益率 `v[i]/v[i-1] - 1`；第一个为 `NaN` |
| `log_returns(values)` | 对数收益率，`NaN` 规则相同 |
| `volatility(returns, periods_per_year)` | 年化样本标准差（日度 252、周度 52、月度 12；传 1 表示不年化） |
| `max_drawdown(values)` | `Drawdown { depth, peak, trough }`：深度（<= 0 的比例）以及峰值和谷值的索引 |

## K 线工具

不启用任何 feature 也可使用。

| 函数 | 结果 |
|---|---|
| `auto_adjust(&bars)` | 按分红和拆股复权后的副本（`close` = `adj_close`；open、high、low 按同一系数缩放） |
| `at_midnight(&bars)` | 把每个 `time` 调整为当天零点的副本（`Bar::date`）；不要用于日内 K 线 |
| `opens`、`highs`、`lows`、`closes`、`adj_closes`、`volumes` | 把某一列提取为 `Vec<f64>` |
| `detect_gaps(&bars, factor)` | `Vec<Gap>`：超过该序列预期间隔 `factor` 倍的缺口 |

`Gap` 包含 `from`、`to`、`expected` 和 `real`。

## 自定义接口与 JSON 工具（`client`）

用于库未覆盖的任何接口：

```rust
let body = client.get_json("/v7/finance/quote", &[("symbols", "AAPL")]).await?;
let body = client.post_json("/v1/finance/screener", &[], Some(&payload)).await?;
```

`path` 可以是相对于客户端主机（`base_url`）的路径，也可以是绝对 URL。两者都会使用会话、重试和 crumb 刷新，自动把 crumb 加入查询参数，并以 `Vec<u8>` 返回响应体。

`json` 模块用于遍历 Yahoo 的动态 JSON：`raw_value`（去掉 `{raw, fmt}` 包装）、`get_path(&value, &["a", "b"])`、`as_f64`、`as_i64`、`as_string` 和 `epoch_to_date`。

## 并发

```rust
let results = parallel_map(symbols, 8, |s| {
    let client = client.clone();
    async move { client.chart_range(&s, &ChartParams::with_range("1y", "1d")).await }
})
.await;
```

`parallel_map(items, workers, f)` 对每个元素运行 `f`，最多同时有 `workers` 个在执行，并按 `items` 的顺序返回结果。`workers` 为 0 时按 1 处理。实际的请求速率由 `ClientBuilder::limiter` 决定，而不是 `workers`。取消该 future 会取消正在执行的元素，并且不会启动尚未开始的元素。

## 语言

`Lang` 用于选择本库生成的文本所使用的语言：`En`（默认）、`Es`、`Zh` 和 `Ja`。

```rust
let client = Client::builder().lang(Lang::Zh).build().await?;
assert_eq!(client.lang(), Lang::Zh);
```

| 项目 | 行为 |
|---|---|
| `ClientBuilder::lang(lang)` | 该客户端生成的错误信息（无效参数、解析失败、Yahoo API 错误、重试耗尽）使用 `lang` |
| `Client::lang()` | 创建客户端时使用的语言 |
| `Lang::from_tag("zh-CN")`、`"ja".parse::<Lang>()` | 解析语言标签，忽略地区和大小写。`Lang::tag()` 返回 `"en"`、`"es"`、`"zh"` 或 `"ja"`；`Lang::ALL` 列出这四种语言 |
| `Cross::text(lang)`、`RsiSignal::text(lang)`、`BbSignal::text(lang)` | 以 `lang` 返回信号文本；`Display` 始终是英语 |
| `Query::to_json_in(lang)` | 与 `to_json` 相同，但错误信息使用 `lang`；`to_json` 和 `Display` 使用英语 |

不翻译的内容：Yahoo 在其自身错误中返回的代码和描述、`reqwest` 的错误、HTTP 状态行（`HTTP 404 <url>: <body>`），以及面向开发者的内部信息。`Lang` 在不启用任何 feature 时也可用。

## 错误

所有网络方法都返回 `rohoo::Result<T>`。错误文本不属于 API 的一部分：请使用下面的方法来分类错误，它们会穿透被包装的错误。

| 方法 | 含义 |
|---|---|
| `is_not_found()` | 资源或代码不存在（HTTP 404 或 Yahoo 的 "Not Found"） |
| `is_rate_limit()` | Yahoo 正在限流（HTTP 429 或 "Too Many Requests"，即使状态码是 200） |
| `is_unauthorized()` | 刷新 crumb 之后仍然出现的 HTTP 401 |
| `status()` | 若出现非 200 的 HTTP 响应，返回其 `StatusError`（状态码、URL、响应体前 300 字节和 `retry_after`） |

`Error` 的变体：`Status`、`Network`、`NotFound`、`RateLimit`、`Api`、`Parse`、`InvalidParams`、`EmptyScreen`、`Limiter`、`Context`、`Exhausted`（`max_attempts` 已用尽）和 `RateLimitExhausted`（`max_retries` 已用尽）；后两者带有生成它们的客户端的 `lang`。

取消：调用都是 `async fn`；通过丢弃 future 或使用 `tokio::time::timeout` 来取消。
