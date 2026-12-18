# rohoo

[English](README.md) | [Español](README.es.md) | 简体中文 | [日本語](README.ja.md)

一个极简的异步 Rust 客户端，用于访问 Yahoo Finance 的非官方接口。它之于 Rust，就像 [`yfinance`](https://github.com/ranaroussi/yfinance) 之于 Python：无需 API key，依赖也很少（`tokio`、`reqwest`、`serde`、`chrono`）。

> **免责声明：** rohoo 与 Yahoo 没有任何关联，也未获其认可。它使用的是**非官方、未公开文档**的接口，这些接口可能在没有任何通知的情况下变更或失效，使用时须遵守 Yahoo 的服务条款。本库面向个人和学习类项目；数据不构成投资建议，用于交易前请自行核实。按“原样”提供（见 [LICENSE](LICENSE)）。

## 安装

```toml
[dependencies]
rohoo = "0.1"
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

需要 Rust 1.88 或更高版本。

### Feature 开关

默认启用全部功能。如果只想编译用到的部分，请关闭默认 feature 并按需选择：

```toml
# 只对自己的 K 线数据计算技术指标：无网络、无 TLS、无 tokio。
rohoo = { version = "0.1", default-features = false, features = ["indicators"] }

# 只要历史行情和报价。
rohoo = { version = "0.1", default-features = false, features = ["rustls-tls", "chart", "quote"] }
```

| Feature | 启用的内容 |
|---|---|
| `client` | `Client`、重试、限速器、hooks、`get_json` / `post_json`、`json` 模块 |
| `chart`、`quote`、`timeseries`、`screener` | 与名称对应的接口（每一个都会启用 `client`） |
| `info` | `Client::info`（为获取 trailing PEG 会启用 `timeseries`） |
| `indicators` | 技术指标与风险指标（纯计算，不需要网络） |
| `rustls-tls`（默认）、`native-tls` | TLS 后端。两者都不选时，`client` 只能使用 http |

## 快速开始

```rust
use rohoo::{closes, rsi, ChartParams, Client};

#[tokio::main]
async fn main() -> rohoo::Result<()> {
    let client = Client::builder().lazy_bootstrap().build().await?;

    // 一年的日 K 线（已按分红和拆股复权），以及一个指标。
    let res = client.chart_range("AAPL", &ChartParams::with_range("1y", "1d")).await?;
    let bars = res.auto_adjusted();
    let rsi14 = rsi(&closes(&bars), 14);
    println!("{} 根 K 线，最新 RSI14 {:.1}", bars.len(), rsi14[rsi14.len() - 1]);

    // 多个代码的实时报价。
    for q in client.quotes(&["AAPL", "MSFT", "BTC-USD"]).await? {
        println!("{} {} {}", q.symbol, q.price, q.currency);
    }
    Ok(())
}
```

## 功能一览

| 我想要… | 使用 |
|---|---|
| 历史价格（OHLCV） | `chart_range`，再用 `auto_adjusted()` 取复权价格，或用 `monthly()` 取月度序列 |
| 批量获取当前价格 | `quotes`（`quotes_partial` 会保留已成功的批次） |
| 公司数据（`Ticker.info` 风格） | `info` |
| 财务报表 | `fundamentals_timeseries` + `timeseries_points` |
| 按条件筛选标的 | `screen`、`screen_predefined`，以及 `rohoo::screener` 中的查询构造器 |
| 技术指标 | `rsi`、`macd`、`sma`、`ema`、`bollinger`、`atr`、`adx`、`mfi`……或用 `compute_indicators` 一次算出整组指标 |
| 风险指标 | `returns`、`volatility`、`max_drawdown` |
| 同时处理多个代码 | `parallel_map` + `ClientBuilder::limiter(IntervalLimiter::new(..))` |
| 任何其他 Yahoo 接口 | `get_json`、`post_json` |

股票（`AAPL`）、ETF（`SPY`）、指数（`^VIX`）、汇率（`CLP=X`）和加密货币（`BTC-USD`）的用法完全一致。

错误可以这样区分：`Error::is_not_found()`（代码不存在或已退市）、`Error::is_rate_limit()`（Yahoo 正在限流）和 `Error::is_unauthorized()`；若存在 HTTP 状态错误，`Error::status()` 会返回它。

## 设计说明

- **异步。** 所有调用都是基于 `tokio` 的 `async fn`；通过丢弃 future（或使用 `tokio::time::timeout`）来取消。`Client::with_retry_policy` 返回一个共享同一会话、但重试策略不同的句柄。
- **时区**来自内置 IANA 数据库的 `chrono-tz`：在 Windows 上无需额外配置。
- **多语言。** 错误信息和指标信号支持英语（默认）、西班牙语、中文和日语：`Client::builder().lang(Lang::Zh)`。详见 [docs/api.zh.md](docs/api.zh.md#语言)。
- **类型化信号。** `IndicatorSet` 使用 `Option<Cross>`、`Option<RsiSignal>` 和 `Option<BbSignal>`；它们的 `Display` 输出可读的文本。

## 文档

每个 feature、类型和函数的完整参考：[docs/api.zh.md](docs/api.zh.md)。

## 测试

```bash
cargo test
```

无需联网：测试使用本地模拟的 Yahoo 服务器（`wiremock`）和从真实 Yahoo 录制的响应（`tests/testdata/`）。指标会与预先计算好的参考值进行比对（`tests/golden.rs`）。

## 许可证

[MIT](LICENSE)
