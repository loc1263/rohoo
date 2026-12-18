# Referencia de rohoo

[English](api.md) | Español | [简体中文](api.zh.md) | [日本語](api.ja.md)

Guía de todo lo que expone la librería, agrupado por feature de Cargo. Para instalar y empezar, ver el [README](../README.es.md).

## Índice

- [Features](#features)
- [Cliente](#cliente)
- [Reintentos, limitador y hooks](#reintentos-limitador-y-hooks)
- [Históricos de precios (`chart`)](#históricos-de-precios-chart)
- [Cotizaciones (`quote`)](#cotizaciones-quote)
- [Datos de la empresa (`info`)](#datos-de-la-empresa-info)
- [Estados financieros (`timeseries`)](#estados-financieros-timeseries)
- [Screener (`screener`)](#screener-screener)
- [Indicadores técnicos (`indicators`)](#indicadores-técnicos-indicators)
- [Métricas de riesgo (`indicators`)](#métricas-de-riesgo-indicators)
- [Utilidades de velas](#utilidades-de-velas)
- [Endpoints propios y utilidades JSON (`client`)](#endpoints-propios-y-utilidades-json-client)
- [Concurrencia](#concurrencia)
- [Idiomas](#idiomas)
- [Errores](#errores)

## Features

Por defecto se activa todo salvo `native-tls`. Cada endpoint es un feature independiente que activa `client`.

| Feature | Activa | Depende de |
|---|---|---|
| `client` | `Client`, `ClientBuilder`, reintentos, limitador, hooks, `parallel_map`, `get_json`/`post_json`, módulo `json`, `Error` | `reqwest`, `tokio`, `serde`, `serde_json`, `url`, `rand`, `futures-util`, `percent-encoding`, `thiserror` |
| `chart` | `chart_range`, `daily_bars`, `ChartParams` | `client` |
| `quote` | `quotes`, `quotes_partial`, `Quote` | `client` |
| `timeseries` | `fundamentals_timeseries`, `trailing_peg`, utilidades de `Point` | `client` |
| `info` | `quote_summary`, `info`, `flatten_info`, `InfoOptions` | `timeseries` |
| `screener` | `screen`, `screen_predefined`, constructor de consultas | `client` |
| `indicators` | Indicadores técnicos y métricas de riesgo | nada (solo `chrono`) |
| `rustls-tls` (default) | TLS con `rustls` | `client` |
| `native-tls` | TLS del sistema operativo | `client` |

Sin ningún feature quedan disponibles `Bar`, `ChartMeta`, `ChartResult`, `Lang` y las utilidades de velas: dependen solo de `chrono` y `chrono-tz`.

Sin `rustls-tls` ni `native-tls`, el cliente solo habla http y Yahoo exige https.

```toml
# Solo indicadores sobre tus propias velas.
rohoo = { version = "0.1", default-features = false, features = ["indicators"] }

# Históricos y cotizaciones, sin el resto.
rohoo = { version = "0.1", default-features = false, features = ["rustls-tls", "chart", "quote"] }
```

## Cliente

`Client` mantiene la sesión con Yahoo (cookie y *crumb*). Es barato de clonar, comparte la sesión y es seguro entre tareas: conviene uno solo por proceso.

```rust
let client = Client::new().await?;
let client = Client::builder().lazy_bootstrap().build().await?;
```

`ClientBuilder` permite configurar:

| Método | Efecto |
|---|---|
| `http_client(reqwest::Client)` | Usa tu propio cliente HTTP; debe crearse con `cookie_store(true)` |
| `base_url(url)` | Cambia el host (por defecto `https://query2.finance.yahoo.com`), p. ej. a `query1` o a un servidor de prueba |
| `consent_url(url)` | Cambia la URL que fija la cookie de sesión (por defecto `https://fc.yahoo.com`) |
| `user_agent(ua)` | Cambia el `User-Agent` |
| `retry_policy(RetryPolicy)` | Reemplaza la política de reintentos |
| `lang(Lang)` | Idioma de los mensajes de error que genera este cliente (por defecto inglés) |
| `lazy_bootstrap()` | `build` no hace requests: la cookie y el crumb se obtienen la primera vez que un endpoint los necesita o tras un HTTP 401. Chart nunca los exige |
| `limiter(impl Limiter)` | Espera antes de cada request HTTP |
| `request_hook(f)` | Llama a `f` después de cada request HTTP |
| `build()` | Crea el cliente; salvo con `lazy_bootstrap`, obtiene antes la cookie y el crumb |

`client.with_retry_policy(p)` devuelve un cliente que comparte la sesión pero usa otra política: por ejemplo, reintentos pacientes en un proceso batch y ninguna espera larga dentro de un request web.

## Reintentos, limitador y hooks

### `RetryPolicy`

Se aplica ante errores de red, HTTP 429 y 5xx. Un HTTP 401 renueva el crumb y consume un intento. Con `max_attempts` 0 y `base_delay` cero se toman los valores por defecto; los demás campos se toman tal cual, así que para cambiar uno conviene partir de `RetryPolicy::default()`.

| Campo | Significado | Por defecto |
|---|---|---|
| `max_attempts` | Intentos totales (1 = sin reintentos) | 4 (`MAX_ATTEMPTS`) |
| `base_delay` | Espera antes del primer reintento; se duplica en cada uno | 200 ms (`RETRY_BASE_DELAY`) |
| `max_delay` | Tope de cada espera, incluida la de `Retry-After`; cero = sin tope | sin tope |
| `jitter` | Suma una fracción aleatoria de hasta `jitter × espera` (0 a 1) | 0 |
| `retry_rate_limit` | Reintenta los 429; con `false` se devuelven de inmediato | `true` |
| `honor_retry_after` | Espera al menos lo que indique `Retry-After` | `false` |
| `on_retry` | `OnRetry`: se llama antes de cada espera con el intento, el error y la espera | `None` |
| `rate_limit` | Si es `Some`, los rate limits tienen presupuesto y backoff propios | `None` |

### `RateLimitPolicy`

Backoff exclusivo para rate limits: antes del reintento `n` espera `min(base_delay·2^(n-1), max_delay) + U(0, jitter)`, y al menos el `Retry-After` si `honor_retry_after`.

| Campo | Significado |
|---|---|
| `max_retries` | Cuántas veces se reintenta; 0 = devolver de inmediato |
| `base_delay`, `max_delay`, `jitter` | Como en `RetryPolicy`, pero `jitter` es una `Duration` |
| `honor_retry_after` | Espera al menos `Retry-After` (este valor no se acota) |

### `Limiter` e `IntervalLimiter`

Un `Limiter` decide cuándo puede salir la siguiente request. Cualquier closure `Fn() -> impl Future<Output = Result<(), BoxError>>` lo cumple; si devuelve error, la llamada termina sin reintentar.

`IntervalLimiter::new(gap)` deja pasar como máximo una request cada `gap`, en orden de llegada, y puede compartirse entre clientes. `Duration::from_millis(40)` son unas 25 requests por segundo.

```rust
let client = Client::builder()
    .limiter(IntervalLimiter::new(Duration::from_millis(40)))
    .build()
    .await?;
```

### `request_hook` y `RequestEvent`

El hook recibe un `RequestEvent` por cada request terminada (incluidos reintentos, bootstrap y renovaciones de crumb). Debe ser rápido y seguro entre hilos.

| Campo | Contenido |
|---|---|
| `method` | `"GET"` o `"POST"` |
| `endpoint` | `"chart"`, `"quoteSummary"`, `"fundamentals"`, `"quote"`, `"screener"`, `"getcrumb"`, `"consent"` u `"other"` |
| `symbol` | Ticker de la request (en `quote`, la lista separada por comas; en screener predefinido, su id) |
| `url` | URL pedida, sin el crumb |
| `attempt` | Número de intento dentro de la llamada (1 = el primero) |
| `status_code` | Status HTTP, o 0 si no hubo respuesta |
| `duration` | Lo que tardó la request, sin la espera del limitador |
| `error` | `Option<&Error>`; `None` si respondió 200 |

## Históricos de precios (`chart`)

```rust
let res = client.chart_range("AAPL", &ChartParams::with_range("1y", "1d")).await?;
let bars = res.auto_adjusted();
```

`ChartParams`:

| Campo | Significado |
|---|---|
| `range` | Rango relativo de Yahoo (`"1mo"`, `"5y"`, `"max"`...) |
| `start`, `end` | Período por fechas; `end` vacío = ahora. Excluyentes con `range`; `end` exige `start` y debe ser posterior |
| `interval` | Granularidad (`"1d"`, `"1wk"`, `"1mo"`...); por defecto `"1d"` |
| `events` | Parámetro `events` de Yahoo; por defecto `"div,splits"` |

Constructores: `ChartParams::with_range("1y", "1d")` y `ChartParams::between(start, end, "1d")`. Los parámetros inválidos se detectan antes de tocar la red y devuelven `Error::InvalidParams`.

`ChartResult`:

- `meta`: `ChartMeta` con `symbol`, `currency`, `instrument_type`, `exchange_timezone_name` y `location` (`Tz` del exchange, UTC si no se reconoce).
- `bars`: `Vec<Bar>` en orden cronológico.
- `dividends` y `splits`: mapas `YYYY-MM-DD` → monto o razón numerador/denominador.
- `auto_adjusted()`: las barras ajustadas por dividendos y splits.
- `monthly()`: una observación por mes calendario del exchange, con la fecha en el día 1 a medianoche UTC y el `adj_close` como valor.

`Bar` tiene `time` (`DateTime<Tz>` en la zona del exchange), `open`, `high`, `low`, `close`, `adj_close` y `volume`. Si la respuesta trae `adjclose`, la barra se descarta cuando su `adj_close` es nulo; si no la trae, `adj_close` = `close` y se descartan las de `close` nulo. Cualquier otro campo nulo queda en `NaN`, nunca en 0.

`client.daily_bars(ticker, start, end)` baja las barras diarias entre `start` (inclusive) y `end` (exclusivo), ya ajustadas y con la hora en la medianoche del exchange. Si Yahoo no devuelve barras, el error cumple `is_not_found()`.

## Cotizaciones (`quote`)

```rust
let quotes = client.quotes(&["AAPL", "MSFT", "BTC-USD"]).await?;
```

- `quotes(symbols)` pide en lotes de `QUOTE_BATCH_SIZE` (100), en serie. Descarta los símbolos vacíos y repetidos; los que Yahoo no conoce no aparecen (no es un error). El orden es el de Yahoo: para buscar por símbolo, indexar por `Quote::symbol`.
- `quotes_partial(symbols)` devuelve `(Vec<Quote>, Option<Error>)`: si un lote falla, conserva lo obtenido en los anteriores.

`Quote` trae `symbol`, `short_name`, `long_name`, `quote_type`, `exchange`, `full_exchange_name`, `currency`, `market_state`, `price`, `previous_close`, `change`, `change_percent` (en porcentaje), `open`, `day_high`, `day_low`, `volume`, `market_cap` y `time` (`Option<DateTime<Tz>>`). Los campos numéricos valen cero si Yahoo no los manda. `raw` conserva todos los campos tal cual.

`Quote::shares()` y `shares_outstanding(&map)` devuelven las acciones en circulación (`sharesOutstanding` o, si falta, `impliedSharesOutstanding`), o 0 si Yahoo no informa ninguna.

## Datos de la empresa (`info`)

```rust
let opts = InfoOptions::default().percent_yield().trailing_peg();
let info = client.info("AAPL", &opts).await?;
let pe = info.get("trailingPE").and_then(rohoo::as_f64);
```

`info` pide `quoteSummary` y devuelve un mapa plano de clave → valor, sin el envoltorio `{raw, fmt}` y sin los nulos. Si una clave aparece en varios módulos gana el primero según el orden de `info_modules()`.

`InfoOptions`:

| Método | Efecto |
|---|---|
| `modules(iter)` | Cambia los módulos pedidos y su prioridad (el primero gana) |
| `percent_yield()` | `dividendYield` en porcentaje (2,79 en vez de 0,0279); si falta, usa `yield` |
| `trailing_peg()` | Agrega `trailingPegRatio` con una request más; si falla, la clave no se agrega y `info` no falla |

Otras funciones:

- `client.quote_summary(ticker, modules)`: devuelve el mapa módulo → contenido sin aplanar.
- `flatten_info(&map, &opts)`: aplana un resultado de `quote_summary` sin tocar la red.
- `info_modules()`: la lista de módulos por defecto, en orden de prioridad. `summaryDetail` va primero porque algunos campos de `defaultKeyStatistics` vienen corruptos en ciertas acciones.

## Estados financieros (`timeseries`)

```rust
let data = client.fundamentals_timeseries("AAPL", &["quarterlyTotalRevenue"]).await?;
let points = timeseries_points(&data, "quarterlyTotalRevenue");
let ttm = sum_last(&points, 4);
```

`fundamentals_timeseries(ticker, types)` devuelve la respuesta de Yahoo tal cual (últimos 6 años). Para extraer una serie:

| Función | Resultado |
|---|---|
| `timeseries_points(&data, typ)` | `Vec<Point>`, la más reciente primero, sin observaciones sin fecha o sin valor |
| `latest_point(&points)` | La observación más reciente |
| `point_on(&points, "2024-09-30")` | La observación de esa fecha (`asOfDate`) |
| `filter_period_type(&points, "3M")` | Solo las de ese período (`"3M"`, `"12M"`, `"TTM"`...) |
| `sum_last(&points, n)` | Suma de las `n` más recientes; con trimestrales y `n` = 4 da el acumulado de 12 meses |

`Point` tiene `date`, `period_type`, `currency` y `value`.

`client.trailing_peg(ticker)` devuelve el último `trailingPegRatio` como `Option<f64>`.

## Screener (`screener`)

```rust
use rohoo::screener::{and, eq, gte, is_in};

let query = and([eq("region", "us"), gte("intradaymarketcap", 1e11), is_in("exchange", ["NMS", "NYQ"])]);
let page = client.screen(&ScreenParams { query, size: 50, ..Default::default() }).await?;
for q in &page.quotes {
    println!("{} {}", q.symbol, q.market_cap);
}
```

Constructores de condiciones: `eq`, `gt`, `lt`, `gte`, `lte`, `btwn(campo, lo, hi)`, `is_in(campo, valores)` (se arma como un `or` de `eq`), `and` y `or`. Con una sola condición, `and` y `or` devuelven esa misma; sin condiciones, una `Query` vacía, que `screen` rechaza. `Query::to_json()` serializa al formato del screener y falla si hay una query vacía.

`ScreenParams`:

| Campo | Significado |
|---|---|
| `query` | La condición; obligatoria |
| `quote_type` | `"EQUITY"` (por defecto), `"ETF"`, `"MUTUALFUND"`... |
| `offset` | Primer resultado a devolver, para paginar |
| `size` | Tamaño de página: 0 = 25, máximo `SCREEN_MAX_SIZE` (250) |
| `sort_field` | Campo de orden; vacío = `"ticker"`. Debe existir para el `quote_type` |
| `sort_asc` | De menor a mayor; por defecto descendente |

`ScreenResult` trae `start` (offset de la página), `count`, `total` y `quotes: Vec<ScreenQuote>`. Una consulta válida sin coincidencias devuelve `total` 0, no un error. `ScreenQuote` tiene `symbol`, `short_name`, `long_name`, `quote_type`, `exchange`, `full_exchange_name`, `region`, `currency`, `market_cap`, `price` y `raw`.

`client.screen_predefined(id, offset, size)` ejecuta una consulta guardada de Yahoo (por ejemplo `"day_gainers"`).

## Indicadores técnicos (`indicators`)

Cálculo puro sobre `&[f64]`; no requiere red. Las ventanas sin historia suficiente quedan en `NaN`. Las funciones que reciben varias columnas devuelven `None` si no tienen el mismo largo.

| Función | Resultado |
|---|---|
| `sma(valores, periodo)` | Media móvil simple |
| `ema(valores, periodo)` | Media móvil exponencial, sembrada con la SMA |
| `rsi(cierres, periodo)` | RSI con suavizado de Wilder |
| `macd(cierres, rápida, lenta, señal)` | `(macd, señal, histograma)` |
| `bollinger(cierres, periodo, desv)` | `(superior, media, inferior)` |
| `atr(h, l, c, periodo)` | ATR |
| `stochastic(h, l, c, k, d)` | `(%K, %D)` |
| `williams_r(h, l, c, periodo)` | Williams %R |
| `adx(h, l, c, periodo)` | ADX |
| `obv(c, volúmenes)` | OBV |
| `vwap(h, l, c, volúmenes)` | VWAP anclado al inicio de la serie |
| `mfi(h, l, c, volúmenes, periodo)` | MFI; una ventana con un dato faltante queda en `NaN` |
| `mfi_skip_nan(...)` | MFI que ignora las barras incompletas |
| `crossovers(rápida, lenta)` | `Vec<i8>`: 1 si la rápida cruza hacia arriba, -1 hacia abajo, 0 sin cruce |

`compute_indicators(&bars)` calcula el conjunto estándar de cada barra y devuelve un `Vec<IndicatorSet>` alineado por índice con la entrada. `compute_indicators_columns(h, l, c, v)` hace lo mismo desde columnas ya extraídas. Usan los precios tal cual vienen; para precios ajustados, pasar antes `auto_adjust(&bars)`.

`IndicatorSet` contiene `sma20`, `ema12`, `ema26`, `rsi14`, `macd`, `macd_signal`, `macd_hist`, `bb_upper`, `bb_middle`, `bb_lower`, `obv`, `volume_sma20`, `atr14`, `stoch_k`, `stoch_d`, `williams_r14`, `vwap` y `adx14`, más tres señales opcionales:

| Campo | Tipo | Valores |
|---|---|---|
| `cross_signal` | `Option<Cross>` | `Golden` (SMA20 cruza hacia arriba a EMA26), `Death` (hacia abajo) |
| `rsi_signal` | `Option<RsiSignal>` | `Overbought` (RSI14 >= 70), `Oversold` (<= 30) |
| `bb_signal` | `Option<BbSignal>` | `AboveUpper`, `BelowLower` |

## Métricas de riesgo (`indicators`)

| Función | Resultado |
|---|---|
| `returns(valores)` | Retornos simples `v[i]/v[i-1] - 1`; el primero es `NaN` |
| `log_returns(valores)` | Retornos logarítmicos, con las mismas reglas de `NaN` |
| `volatility(retornos, periodos_por_año)` | Desviación estándar muestral anualizada (252 diario, 52 semanal, 12 mensual; 1 para no anualizar) |
| `max_drawdown(valores)` | `Drawdown { depth, peak, trough }`: profundidad como fracción <= 0 e índices del máximo y del mínimo |

## Utilidades de velas

Disponibles sin ningún feature.

| Función | Resultado |
|---|---|
| `auto_adjust(&bars)` | Copia ajustada por dividendos y splits (`close` = `adj_close`; open, high y low se escalan con el mismo factor) |
| `at_midnight(&bars)` | Copia con cada `time` llevado a la medianoche de su día (`Bar::date`); no usar con barras intradía |
| `opens`, `highs`, `lows`, `closes`, `adj_closes`, `volumes` | Extraen una columna como `Vec<f64>` |
| `detect_gaps(&bars, factor)` | `Vec<Gap>` con los huecos que superan `factor` veces el intervalo esperado de la serie |

`Gap` tiene `from`, `to`, `expected` y `real`.

## Endpoints propios y utilidades JSON (`client`)

Para cualquier endpoint que la librería no cubra:

```rust
let body = client.get_json("/v7/finance/quote", &[("symbols", "AAPL")]).await?;
let body = client.post_json("/v1/finance/screener", &[], Some(&payload)).await?;
```

`path` es relativo al host del cliente (`base_url`) o una URL absoluta. Ambos usan la sesión, los reintentos y la renovación del crumb, agregan el crumb a la query por ti y devuelven el cuerpo como `Vec<u8>`.

El módulo `json` ayuda a recorrer el JSON dinámico de Yahoo: `raw_value` (quita el envoltorio `{raw, fmt}`), `get_path(&valor, &["a", "b"])`, `as_f64`, `as_i64`, `as_string` y `epoch_to_date`.

## Concurrencia

```rust
let results = parallel_map(symbols, 8, |s| {
    let client = client.clone();
    async move { client.chart_range(&s, &ChartParams::with_range("1y", "1d")).await }
})
.await;
```

`parallel_map(items, workers, f)` corre `f` sobre cada elemento con hasta `workers` en vuelo y devuelve los resultados en el mismo orden que `items`. `workers` 0 se toma como 1. El ritmo real de las requests lo fija `ClientBuilder::limiter`, no `workers`. Cancelar el futuro cancela los elementos en curso y no inicia los pendientes.

## Idiomas

`Lang` elige el idioma de los textos que produce la librería: `En` (por defecto), `Es`, `Zh` y `Ja`.

```rust
let client = Client::builder().lang(Lang::Zh).build().await?;
assert_eq!(client.lang(), Lang::Zh);
```

| Elemento | Comportamiento |
|---|---|
| `ClientBuilder::lang(lang)` | Los mensajes de error que genera ese cliente (parámetros inválidos, fallas de parseo, errores de la API de Yahoo, reintentos agotados) salen en `lang` |
| `Client::lang()` | El idioma con que se creó el cliente |
| `Lang::from_tag("zh-CN")`, `"ja".parse::<Lang>()` | Interpretan una etiqueta de idioma; ignoran región y mayúsculas. `Lang::tag()` devuelve `"en"`, `"es"`, `"zh"` o `"ja"`; `Lang::ALL` lista los cuatro |
| `Cross::text(lang)`, `RsiSignal::text(lang)`, `BbSignal::text(lang)` | Texto de la señal en `lang`; `Display` siempre es inglés |
| `Query::to_json_in(lang)` | Como `to_json`, con el error en `lang`; `to_json` y `Display` usan inglés |

No se traducen: el código y la descripción que Yahoo manda en sus propios errores, los errores de `reqwest`, la línea de estado HTTP (`HTTP 404 <url>: <cuerpo>`) y los mensajes internos pensados para desarrolladores. `Lang` está disponible sin ningún feature.

## Errores

Todos los métodos de red devuelven `rohoo::Result<T>`. El texto de los errores no es parte de la API: para clasificarlos usar los métodos, que atraviesan los errores envueltos.

| Método | Significa |
|---|---|
| `is_not_found()` | Símbolo o recurso inexistente (HTTP 404 o "Not Found" de Yahoo) |
| `is_rate_limit()` | Yahoo está limitando la tasa (HTTP 429 o "Too Many Requests", incluso con status 200) |
| `is_unauthorized()` | HTTP 401 que persistió tras renovar el crumb |
| `status()` | El `StatusError` (código, URL, primeros 300 bytes del cuerpo y `retry_after`), si hubo una respuesta HTTP no 200 |

Variantes de `Error`: `Status`, `Network`, `NotFound`, `RateLimit`, `Api`, `Parse`, `InvalidParams`, `EmptyScreen`, `Limiter`, `Context`, `Exhausted` (se agotó `max_attempts`) y `RateLimitExhausted` (se agotó `max_retries`); estos dos llevan el `lang` del cliente que los produjo.

Cancelación: las llamadas son `async fn`; se cancelan soltando el futuro o con `tokio::time::timeout`.
