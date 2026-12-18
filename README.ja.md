# rohoo

[English](README.md) | [Español](README.es.md) | [简体中文](README.zh.md) | 日本語

Yahoo Finance の非公式エンドポイントを扱う、ミニマルな非同期 Rust クライアントです。Python における [`yfinance`](https://github.com/ranaroussi/yfinance) の Rust 版にあたり、API キーは不要で、依存クレートも少数（`tokio`、`reqwest`、`serde`、`chrono`）です。

> **免責事項:** rohoo は Yahoo と提携しておらず、Yahoo の承認も受けていません。**非公式で文書化されていない**エンドポイントを使用しており、予告なく変更または利用不能になる場合があります。利用は Yahoo の利用規約に従います。個人利用・学習用途を想定しており、データは投資助言ではありません。取引に使う前に必ず確認してください。「現状のまま」提供されます（[LICENSE](LICENSE) を参照）。

## インストール

```toml
[dependencies]
rohoo = "0.1"
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

Rust 1.88 以降が必要です。

### フィーチャーフラグ

デフォルトではすべて有効です。使う機能だけをコンパイルしたい場合は、デフォルトを無効にして必要なものを選びます。

```toml
# 手元のローソク足に対するテクニカル指標のみ：ネットワークも TLS も tokio も不要。
rohoo = { version = "0.1", default-features = false, features = ["indicators"] }

# 株価履歴と気配値のみ。
rohoo = { version = "0.1", default-features = false, features = ["rustls-tls", "chart", "quote"] }
```

| フィーチャー | 有効になるもの |
|---|---|
| `client` | `Client`、リトライ、レートリミッター、フック、`get_json` / `post_json`、`json` モジュール |
| `chart`、`quote`、`timeseries`、`screener` | 名前に対応するエンドポイント（いずれも `client` を有効にします） |
| `info` | `Client::info`（trailing PEG のために `timeseries` を有効にします） |
| `indicators` | テクニカル指標とリスク指標（純粋な計算のみ、ネットワーク不要） |
| `rustls-tls`（デフォルト）、`native-tls` | TLS バックエンド。どちらも選ばない場合、`client` は http でしか通信できません |

## クイックスタート

```rust
use rohoo::{closes, rsi, ChartParams, Client};

#[tokio::main]
async fn main() -> rohoo::Result<()> {
    let client = Client::builder().lazy_bootstrap().build().await?;

    // 配当・株式分割で調整した 1 年分の日足と、指標を 1 つ。
    let res = client.chart_range("AAPL", &ChartParams::with_range("1y", "1d")).await?;
    let bars = res.auto_adjusted();
    let rsi14 = rsi(&closes(&bars), 14);
    println!("{} 本のローソク足、最新の RSI14 は {:.1}", bars.len(), rsi14[rsi14.len() - 1]);

    // 複数銘柄の現在の気配値。
    for q in client.quotes(&["AAPL", "MSFT", "BTC-USD"]).await? {
        println!("{} {} {}", q.symbol, q.price, q.currency);
    }
    Ok(())
}
```

## できること

| やりたいこと | 使うもの |
|---|---|
| 株価履歴（OHLCV） | `chart_range`、続けて調整後価格は `auto_adjusted()`、月次系列は `monthly()` |
| 多数の銘柄の現在価格 | `quotes`（`quotes_partial` は成功したバッチを保持します） |
| 企業データ（`Ticker.info` 形式） | `info` |
| 財務諸表 | `fundamentals_timeseries` + `timeseries_points` |
| 条件で銘柄を検索 | `screen`、`screen_predefined`、および `rohoo::screener` のクエリビルダー |
| テクニカル指標 | `rsi`、`macd`、`sma`、`ema`、`bollinger`、`atr`、`adx`、`mfi`……、または一式を計算する `compute_indicators` |
| リスク指標 | `returns`、`volatility`、`max_drawdown` |
| 多数の銘柄を同時に処理 | `parallel_map` + `ClientBuilder::limiter(IntervalLimiter::new(..))` |
| その他の Yahoo エンドポイント | `get_json`、`post_json` |

株式（`AAPL`）、ETF（`SPY`）、指数（`^VIX`）、為替（`CLP=X`）、暗号資産（`BTC-USD`）はすべて同じ方法で扱えます。

エラーは `Error::is_not_found()`（存在しない、または上場廃止の銘柄）、`Error::is_rate_limit()`（Yahoo によるレート制限）、`Error::is_unauthorized()` で判別できます。HTTP ステータスエラーがある場合は `Error::status()` が返します。

## 設計メモ

- **非同期。** 呼び出しはすべて `tokio` 上の `async fn` です。キャンセルは future を drop する（または `tokio::time::timeout` を使う）ことで行います。`Client::with_retry_policy` は、同じセッションを共有しつつリトライ方針だけが異なるハンドルを返します。
- **タイムゾーン**は IANA データベースを内蔵した `chrono-tz` から取得します。Windows でも追加設定は不要です。
- **多言語対応。** エラーメッセージと指標のシグナルは、英語（デフォルト）、スペイン語、中国語、日本語で出力できます：`Client::builder().lang(Lang::Ja)`。詳細は [docs/api.ja.md](docs/api.ja.md#言語) を参照してください。
- **型付きシグナル。** `IndicatorSet` は `Option<Cross>`、`Option<RsiSignal>`、`Option<BbSignal>` を使います。これらの `Display` は読みやすいテキストを返します。

## ドキュメント

すべてのフィーチャー、型、関数の完全なリファレンス：[docs/api.ja.md](docs/api.ja.md)。

## テスト

```bash
cargo test
```

ネットワークは不要です。テストはローカルの模擬 Yahoo サーバー（`wiremock`）と、実際の Yahoo から記録したレスポンス（`tests/testdata/`）を使います。指標は事前に計算した基準値と照合されます（`tests/golden.rs`）。

## ライセンス

[MIT](LICENSE)
