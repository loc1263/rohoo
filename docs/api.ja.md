# rohoo リファレンス

[English](api.md) | [Español](api.es.md) | [简体中文](api.zh.md) | 日本語

このライブラリが提供するすべての機能を、Cargo のフィーチャーごとにまとめたガイドです。インストール方法と最初の例は [README](../README.ja.md) を参照してください。

## 目次

- [フィーチャー](#フィーチャー)
- [クライアント](#クライアント)
- [リトライ、リミッター、フック](#リトライリミッターフック)
- [株価履歴（`chart`）](#株価履歴chart)
- [気配値（`quote`）](#気配値quote)
- [企業データ（`info`）](#企業データinfo)
- [財務諸表（`timeseries`）](#財務諸表timeseries)
- [スクリーナー（`screener`）](#スクリーナーscreener)
- [テクニカル指標（`indicators`）](#テクニカル指標indicators)
- [リスク指標（`indicators`）](#リスク指標indicators)
- [ローソク足ユーティリティ](#ローソク足ユーティリティ)
- [独自エンドポイントと JSON ヘルパー（`client`）](#独自エンドポイントと-json-ヘルパーclient)
- [並行処理](#並行処理)
- [言語](#言語)
- [エラー](#エラー)

## フィーチャー

`native-tls` を除き、デフォルトですべて有効です。各エンドポイントは独立したフィーチャーで、有効にすると `client` も有効になります。

| フィーチャー | 有効になるもの | 依存先 |
|---|---|---|
| `client` | `Client`、`ClientBuilder`、リトライ、リミッター、フック、`parallel_map`、`get_json`/`post_json`、`json` モジュール、`Error` | `reqwest`、`tokio`、`serde`、`serde_json`、`url`、`rand`、`futures-util`、`percent-encoding`、`thiserror` |
| `chart` | `chart_range`、`daily_bars`、`ChartParams` | `client` |
| `quote` | `quotes`、`quotes_partial`、`Quote` | `client` |
| `timeseries` | `fundamentals_timeseries`、`trailing_peg`、`Point` のヘルパー | `client` |
| `info` | `quote_summary`、`info`、`flatten_info`、`InfoOptions` | `timeseries` |
| `screener` | `screen`、`screen_predefined`、クエリビルダー | `client` |
| `indicators` | テクニカル指標とリスク指標 | なし（`chrono` のみ） |
| `rustls-tls`（デフォルト） | `rustls` による TLS | `client` |
| `native-tls` | OS 標準の TLS | `client` |

フィーチャーを一つも有効にしなくても、`Bar`、`ChartMeta`、`ChartResult`、`Lang`、およびローソク足ユーティリティは使えます。これらが依存するのは `chrono` と `chrono-tz` だけです。

`rustls-tls` も `native-tls` も有効にしない場合、クライアントは http でしか通信できず、Yahoo は https を要求します。

```toml
# 手元のローソク足に対する指標のみ。
rohoo = { version = "0.1", default-features = false, features = ["indicators"] }

# 株価履歴と気配値のみ、それ以外は不要。
rohoo = { version = "0.1", default-features = false, features = ["rustls-tls", "chart", "quote"] }
```

## クライアント

`Client` は Yahoo とのセッション（cookie と *crumb*）を保持します。クローンのコストは小さく、セッションを共有し、タスク間で安全に使えます。1 プロセスにつき 1 つあれば十分です。

```rust
let client = Client::new().await?;
let client = Client::builder().lazy_bootstrap().build().await?;
```

`ClientBuilder` のオプション：

| メソッド | 効果 |
|---|---|
| `http_client(reqwest::Client)` | 独自の HTTP クライアントを使う。`cookie_store(true)` で作成する必要があります |
| `base_url(url)` | ホストを変更する（デフォルトは `https://query2.finance.yahoo.com`）。例：`query1` やテスト用サーバー |
| `consent_url(url)` | セッション cookie を設定する URL を変更する（デフォルトは `https://fc.yahoo.com`） |
| `user_agent(ua)` | `User-Agent` を変更する |
| `retry_policy(RetryPolicy)` | リトライ方針を置き換える |
| `lang(Lang)` | このクライアントが生成するエラーメッセージの言語を設定する（デフォルトは英語） |
| `lazy_bootstrap()` | `build` はリクエストを送りません。cookie と crumb は、エンドポイントが最初に必要としたとき、または HTTP 401 の後に取得されます。chart は必要としません |
| `limiter(impl Limiter)` | すべての HTTP リクエストの前に待機する |
| `request_hook(f)` | すべての HTTP リクエストの後に `f` を呼ぶ |
| `build()` | クライアントを作成する。`lazy_bootstrap` が設定されていない限り、先に cookie と crumb を取得します |

`client.with_retry_policy(p)` は、セッションを共有しつつ別の方針を使うクライアントを返します。たとえば、バッチ処理では粘り強くリトライし、Web リクエストの内部では長く待たない、といった使い分けができます。

## リトライ、リミッター、フック

### `RetryPolicy`

ネットワークエラー、HTTP 429、5xx に適用されます。HTTP 401 は crumb を更新し、試行を 1 回消費します。`max_attempts` が 0、`base_delay` がゼロの場合はデフォルト値が使われ、他のフィールドは指定どおりに扱われます。1 つだけ変えたい場合は `RetryPolicy::default()` から始めてください。

| フィールド | 意味 | デフォルト |
|---|---|---|
| `max_attempts` | 総試行回数（1 = リトライなし） | 4（`MAX_ATTEMPTS`） |
| `base_delay` | 最初のリトライ前の待ち時間。リトライごとに倍になる | 200 ms（`RETRY_BASE_DELAY`） |
| `max_delay` | 各待ち時間の上限（`Retry-After` を含む）。ゼロ = 上限なし | 上限なし |
| `jitter` | 最大 `jitter × 待ち時間` のランダムな割合を加える（0 から 1） | 0 |
| `retry_rate_limit` | 429 をリトライする。`false` なら即座に返す | `true` |
| `honor_retry_after` | `Retry-After` ヘッダーの時間以上は待つ | `false` |
| `on_retry` | `OnRetry`：各待機の前に、試行回数・エラー・待ち時間とともに呼ばれる | `None` |
| `rate_limit` | `Some` の場合、レート制限は専用の予算とバックオフを持つ | `None` |

### `RateLimitPolicy`

レート制限専用のバックオフです。`n` 回目のリトライの前に `min(base_delay·2^(n-1), max_delay) + U(0, jitter)` だけ待ち、`honor_retry_after` が有効なら少なくとも `Retry-After` の時間は待ちます。

| フィールド | 意味 |
|---|---|
| `max_retries` | リトライする回数。0 = 即座に返す |
| `base_delay`、`max_delay`、`jitter` | `RetryPolicy` と同じ。ただし `jitter` は `Duration` |
| `honor_retry_after` | 少なくとも `Retry-After` は待つ（この値には上限が適用されません） |

### `Limiter` と `IntervalLimiter`

`Limiter` は、次のリクエストをいつ送ってよいかを決めます。`Fn() -> impl Future<Output = Result<(), BoxError>>` を満たすクロージャであれば何でも使えます。エラーを返すと、その呼び出しはリトライなしで終了します。

`IntervalLimiter::new(gap)` は `gap` ごとに最大 1 件のリクエストを、到着順に通します。複数のクライアントで共有できます。`Duration::from_millis(40)` は毎秒約 25 リクエストに相当します。

```rust
let client = Client::builder()
    .limiter(IntervalLimiter::new(Duration::from_millis(40)))
    .build()
    .await?;
```

### `request_hook` と `RequestEvent`

フックは、完了したすべてのリクエスト（リトライ、ブートストラップ、crumb の更新を含む）ごとに `RequestEvent` を受け取ります。高速でスレッドセーフである必要があります。

| フィールド | 内容 |
|---|---|
| `method` | `"GET"` または `"POST"` |
| `endpoint` | `"chart"`、`"quoteSummary"`、`"fundamentals"`、`"quote"`、`"screener"`、`"getcrumb"`、`"consent"`、`"other"` のいずれか |
| `symbol` | リクエストの銘柄（`quote` ではカンマ区切りの一覧、定義済みスクリーナーではその id） |
| `url` | リクエストした URL（crumb は除く） |
| `attempt` | 呼び出し内での試行番号（1 = 最初） |
| `status_code` | HTTP ステータス。応答がない場合は 0 |
| `duration` | リクエストにかかった時間（リミッターの待機を除く） |
| `error` | `Option<&Error>`。200 が返った場合は `None` |

## 株価履歴（`chart`）

```rust
let res = client.chart_range("AAPL", &ChartParams::with_range("1y", "1d")).await?;
let bars = res.auto_adjusted();
```

`ChartParams`：

| フィールド | 意味 |
|---|---|
| `range` | Yahoo の相対期間（`"1mo"`、`"5y"`、`"max"`……） |
| `start`、`end` | 日付による期間指定。`end` が空 = 現在。`range` とは同時に指定できません。`end` には `start` が必要で、`start` より後でなければなりません |
| `interval` | 粒度（`"1d"`、`"1wk"`、`"1mo"`……）。デフォルトは `"1d"` |
| `events` | Yahoo の `events` パラメーター。デフォルトは `"div,splits"` |

コンストラクター：`ChartParams::with_range("1y", "1d")` と `ChartParams::between(start, end, "1d")`。無効なパラメーターはネットワークに触れる前に検出され、`Error::InvalidParams` が返ります。

`ChartResult`：

- `meta`：`ChartMeta`。`symbol`、`currency`、`instrument_type`、`exchange_timezone_name`、`location`（取引所の `Tz`。不明な場合は UTC）を持ちます。
- `bars`：時系列順の `Vec<Bar>`。
- `dividends` と `splits`：`YYYY-MM-DD` → 金額、または分子/分母の比率のマップ。
- `auto_adjusted()`：配当・株式分割で調整したローソク足。
- `monthly()`：取引所の暦月ごとに 1 件の観測値。日付は UTC の月初 0 時、値は `adj_close`。

`Bar` は `time`（取引所のタイムゾーンの `DateTime<Tz>`）、`open`、`high`、`low`、`close`、`adj_close`、`volume` を持ちます。レスポンスに `adjclose` がある場合は `adj_close` が null のバーを破棄し、ない場合は `adj_close` = `close` として `close` が null のバーを破棄します。それ以外の null のフィールドは 0 ではなく `NaN` になります。

`client.daily_bars(ticker, start, end)` は、`start`（含む）から `end`（含まない）までの日足をダウンロードします。調整済みで、時刻は取引所のその日の 0 時に揃えられます。Yahoo がバーを 1 つも返さなかった場合、エラーは `is_not_found()` を満たします。

## 気配値（`quote`）

```rust
let quotes = client.quotes(&["AAPL", "MSFT", "BTC-USD"]).await?;
```

- `quotes(symbols)` は `QUOTE_BATCH_SIZE`（100）件ずつのバッチで、順番にリクエストします。空の銘柄と重複は除かれ、Yahoo が知らない銘柄は結果に含まれません（エラーではありません）。順序は Yahoo が返したとおりです。銘柄で探すには `Quote::symbol` をキーにしてください。
- `quotes_partial(symbols)` は `(Vec<Quote>, Option<Error>)` を返します。バッチが失敗した場合、それ以前のバッチで取得できた分を保持します。

`Quote` は `symbol`、`short_name`、`long_name`、`quote_type`、`exchange`、`full_exchange_name`、`currency`、`market_state`、`price`、`previous_close`、`change`、`change_percent`（パーセント）、`open`、`day_high`、`day_low`、`volume`、`market_cap`、`time`（`Option<DateTime<Tz>>`）を持ちます。数値フィールドは、Yahoo が返さない場合はゼロです。`raw` はすべてのフィールドを受信したまま保持します。

`Quote::shares()` と `shares_outstanding(&map)` は発行済み株式数（`sharesOutstanding`、ない場合は `impliedSharesOutstanding`）を返し、Yahoo がどちらも返さない場合は 0 です。

## 企業データ（`info`）

```rust
let opts = InfoOptions::default().percent_yield().trailing_peg();
let info = client.info("AAPL", &opts).await?;
let pe = info.get("trailingPE").and_then(rohoo::as_f64);
```

`info` は `quoteSummary` をリクエストし、`{raw, fmt}` のラッパーと null を取り除いた、フラットな「キー → 値」のマップを返します。同じキーが複数のモジュールに現れる場合は、`info_modules()` の順序で最初のものが優先されます。

`InfoOptions`：

| メソッド | 効果 |
|---|---|
| `modules(iter)` | リクエストするモジュールとその優先順位を変更する（最初のものが優先） |
| `percent_yield()` | `dividendYield` をパーセントで返す（0.0279 ではなく 2.79）。ない場合は `yield` を使う |
| `trailing_peg()` | リクエストを 1 回追加して `trailingPegRatio` を加える。失敗してもキーが追加されないだけで、`info` は失敗しません |

その他の関数：

- `client.quote_summary(ticker, modules)`：フラット化していない「モジュール → 内容」のマップを返します。
- `flatten_info(&map, &opts)`：ネットワークを使わずに `quote_summary` の結果をフラット化します。
- `info_modules()`：デフォルトのモジュール一覧（優先順）。一部の銘柄で `defaultKeyStatistics` の値が壊れているため、`summaryDetail` が先頭にあります。

## 財務諸表（`timeseries`）

```rust
let data = client.fundamentals_timeseries("AAPL", &["quarterlyTotalRevenue"]).await?;
let points = timeseries_points(&data, "quarterlyTotalRevenue");
let ttm = sum_last(&points, 4);
```

`fundamentals_timeseries(ticker, types)` は Yahoo のレスポンスをそのまま返します（直近 6 年分）。系列を取り出すには：

| 関数 | 結果 |
|---|---|
| `timeseries_points(&data, typ)` | `Vec<Point>`。新しい順で、日付または値がない観測値は除く |
| `latest_point(&points)` | 最新の観測値 |
| `point_on(&points, "2024-09-30")` | その日付（`asOfDate`）の観測値 |
| `filter_period_type(&points, "3M")` | 指定した期間タイプのみ（`"3M"`、`"12M"`、`"TTM"`……） |
| `sum_last(&points, n)` | 直近 `n` 件の合計。四半期データで `n` = 4 なら直近 12 か月の合計 |

`Point` は `date`、`period_type`、`currency`、`value` を持ちます。

`client.trailing_peg(ticker)` は最新の `trailingPegRatio` を `Option<f64>` で返します。

## スクリーナー（`screener`）

```rust
use rohoo::screener::{and, eq, gte, is_in};

let query = and([eq("region", "us"), gte("intradaymarketcap", 1e11), is_in("exchange", ["NMS", "NYQ"])]);
let page = client.screen(&ScreenParams { query, size: 50, ..Default::default() }).await?;
for q in &page.quotes {
    println!("{} {}", q.symbol, q.market_cap);
}
```

条件ビルダー：`eq`、`gt`、`lt`、`gte`、`lte`、`btwn(フィールド, 下限, 上限)`、`is_in(フィールド, 値の一覧)`（`eq` の `or` として構築されます）、`and`、`or`。条件が 1 つだけの場合、`and` と `or` はそれをそのまま返し、条件がない場合は空の `Query` を返します（`screen` はこれを拒否します）。`Query::to_json()` はスクリーナーの形式にシリアライズし、入れ子かどうかにかかわらず空のクエリがあると失敗します。

`ScreenParams`：

| フィールド | 意味 |
|---|---|
| `query` | 条件。必須 |
| `quote_type` | `"EQUITY"`（デフォルト）、`"ETF"`、`"MUTUALFUND"`…… |
| `offset` | 返す最初の結果。ページングに使う |
| `size` | ページサイズ：0 = 25、最大は `SCREEN_MAX_SIZE`（250） |
| `sort_field` | ソートするフィールド。空 = `"ticker"`。`quote_type` に存在するものを指定する |
| `sort_asc` | 昇順。デフォルトは降順 |

`ScreenResult` は `start`（そのページのオフセット）、`count`、`total`、`quotes: Vec<ScreenQuote>` を持ちます。有効なクエリで一致するものがない場合は、エラーではなく `total` が 0 になります。`ScreenQuote` は `symbol`、`short_name`、`long_name`、`quote_type`、`exchange`、`full_exchange_name`、`region`、`currency`、`market_cap`、`price`、`raw` を持ちます。

`client.screen_predefined(id, offset, size)` は Yahoo の保存済みスクリーン（例：`"day_gainers"`）を実行します。

## テクニカル指標（`indicators`）

`&[f64]` に対する純粋な計算で、ネットワークは不要です。履歴が足りないウィンドウは `NaN` になります。複数の列を受け取る関数は、長さが異なると `None` を返します。

| 関数 | 結果 |
|---|---|
| `sma(values, period)` | 単純移動平均 |
| `ema(values, period)` | 指数移動平均（SMA を初期値とする） |
| `rsi(closes, period)` | Wilder 平滑化による RSI |
| `macd(closes, fast, slow, signal)` | `(macd, signal, histogram)` |
| `bollinger(closes, period, std_dev)` | `(上限, 中央, 下限)` |
| `atr(h, l, c, period)` | ATR |
| `stochastic(h, l, c, k, d)` | `(%K, %D)` |
| `williams_r(h, l, c, period)` | ウィリアムズ %R |
| `adx(h, l, c, period)` | ADX |
| `obv(c, volumes)` | OBV |
| `vwap(h, l, c, volumes)` | 系列の先頭を起点とする VWAP |
| `mfi(h, l, c, volumes, period)` | MFI。欠損値を含むウィンドウは `NaN` |
| `mfi_skip_nan(...)` | 不完全なバーを無視する MFI |
| `crossovers(fast, slow)` | `Vec<i8>`：短期線が上抜けたら 1、下抜けたら -1、交差なしは 0 |

`compute_indicators(&bars)` は各バーの標準的な指標セットを計算し、入力とインデックスが揃った `Vec<IndicatorSet>` を返します。`compute_indicators_columns(h, l, c, v)` は、すでに取り出した列から同じ計算を行います。どちらも価格をそのまま使います。調整後価格を使いたい場合は、先に `auto_adjust(&bars)` を呼んでください。

`IndicatorSet` は `sma20`、`ema12`、`ema26`、`rsi14`、`macd`、`macd_signal`、`macd_hist`、`bb_upper`、`bb_middle`、`bb_lower`、`obv`、`volume_sma20`、`atr14`、`stoch_k`、`stoch_d`、`williams_r14`、`vwap`、`adx14` に加えて、3 つの任意のシグナルを持ちます。

| フィールド | 型 | 値 |
|---|---|---|
| `cross_signal` | `Option<Cross>` | `Golden`（SMA20 が EMA26 を上抜け）、`Death`（下抜け） |
| `rsi_signal` | `Option<RsiSignal>` | `Overbought`（RSI14 >= 70）、`Oversold`（<= 30） |
| `bb_signal` | `Option<BbSignal>` | `AboveUpper`、`BelowLower` |

## リスク指標（`indicators`）

| 関数 | 結果 |
|---|---|
| `returns(values)` | 単純リターン `v[i]/v[i-1] - 1`。最初の値は `NaN` |
| `log_returns(values)` | 対数リターン。`NaN` の扱いは同じ |
| `volatility(returns, periods_per_year)` | 年率換算した標本標準偏差（日次 252、週次 52、月次 12。年率換算しない場合は 1） |
| `max_drawdown(values)` | `Drawdown { depth, peak, trough }`：深さ（0 以下の比率）と、ピークおよびボトムのインデックス |

## ローソク足ユーティリティ

フィーチャーを何も有効にしなくても使えます。

| 関数 | 結果 |
|---|---|
| `auto_adjust(&bars)` | 配当・株式分割で調整したコピー（`close` = `adj_close`。open、high、low は同じ係数でスケール） |
| `at_midnight(&bars)` | 各 `time` をその日の 0 時に揃えたコピー（`Bar::date`）。日中足には使わないでください |
| `opens`、`highs`、`lows`、`closes`、`adj_closes`、`volumes` | 1 つの列を `Vec<f64>` として取り出す |
| `detect_gaps(&bars, factor)` | 系列の想定間隔の `factor` 倍を超えるギャップの `Vec<Gap>` |

`Gap` は `from`、`to`、`expected`、`real` を持ちます。

## 独自エンドポイントと JSON ヘルパー（`client`）

ライブラリが対応していないエンドポイント向けです。

```rust
let body = client.get_json("/v7/finance/quote", &[("symbols", "AAPL")]).await?;
let body = client.post_json("/v1/finance/screener", &[], Some(&payload)).await?;
```

`path` はクライアントのホスト（`base_url`）からの相対パスか、絶対 URL です。どちらもセッション、リトライ、crumb の更新を利用し、crumb を自動的にクエリへ追加して、レスポンスボディを `Vec<u8>` で返します。

`json` モジュールは、Yahoo の動的な JSON をたどるのに役立ちます：`raw_value`（`{raw, fmt}` のラッパーを外す）、`get_path(&value, &["a", "b"])`、`as_f64`、`as_i64`、`as_string`、`epoch_to_date`。

## 並行処理

```rust
let results = parallel_map(symbols, 8, |s| {
    let client = client.clone();
    async move { client.chart_range(&s, &ChartParams::with_range("1y", "1d")).await }
})
.await;
```

`parallel_map(items, workers, f)` は各要素に対して `f` を最大 `workers` 件まで同時に実行し、`items` と同じ順序で結果を返します。`workers` が 0 の場合は 1 として扱われます。実際のリクエストレートを決めるのは `workers` ではなく `ClientBuilder::limiter` です。future をキャンセルすると、実行中の要素がキャンセルされ、未着手の要素は開始されません。

## 言語

`Lang` は、ライブラリが生成するテキストの言語を選びます：`En`（デフォルト）、`Es`、`Zh`、`Ja`。

```rust
let client = Client::builder().lang(Lang::Ja).build().await?;
assert_eq!(client.lang(), Lang::Ja);
```

| 項目 | 動作 |
|---|---|
| `ClientBuilder::lang(lang)` | そのクライアントが生成するエラーメッセージ（無効なパラメーター、解析の失敗、Yahoo API のエラー、リトライ回数の超過）が `lang` で出力される |
| `Client::lang()` | クライアントの作成時に指定した言語 |
| `Lang::from_tag("zh-CN")`、`"ja".parse::<Lang>()` | 言語タグを解釈する（地域と大文字小文字は無視）。`Lang::tag()` は `"en"`、`"es"`、`"zh"`、`"ja"` のいずれかを返し、`Lang::ALL` は 4 言語の一覧 |
| `Cross::text(lang)`、`RsiSignal::text(lang)`、`BbSignal::text(lang)` | `lang` でのシグナルのテキスト。`Display` は常に英語 |
| `Query::to_json_in(lang)` | `to_json` と同じだが、エラーが `lang` になる。`to_json` と `Display` は英語 |

翻訳されないもの：Yahoo 自身のエラーに含まれるコードと説明、`reqwest` のエラー、HTTP ステータス行（`HTTP 404 <url>: <body>`）、開発者向けの内部メッセージ。`Lang` はフィーチャーを何も有効にしなくても利用できます。

## エラー

ネットワークを使うメソッドはすべて `rohoo::Result<T>` を返します。エラーの文言は API の一部ではありません。エラーの分類には以下のメソッドを使ってください。ラップされたエラーも辿って判定します。

| メソッド | 意味 |
|---|---|
| `is_not_found()` | リソースまたは銘柄が存在しない（HTTP 404 または Yahoo の "Not Found"） |
| `is_rate_limit()` | Yahoo がレート制限をかけている（HTTP 429 または "Too Many Requests"。ステータスが 200 でも該当） |
| `is_unauthorized()` | crumb を更新した後も解消しなかった HTTP 401 |
| `status()` | 200 以外の HTTP レスポンスがあった場合の `StatusError`（ステータスコード、URL、ボディの先頭 300 バイト、`retry_after`） |

`Error` のバリアント：`Status`、`Network`、`NotFound`、`RateLimit`、`Api`、`Parse`、`InvalidParams`、`EmptyScreen`、`Limiter`、`Context`、`Exhausted`（`max_attempts` を使い切った）、`RateLimitExhausted`（`max_retries` を使い切った）。後の 2 つは、生成したクライアントの `lang` を持ちます。

キャンセル：呼び出しは `async fn` です。future を drop するか、`tokio::time::timeout` でキャンセルします。
