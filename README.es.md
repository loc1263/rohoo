# rohoo

[English](README.md) | Español | [简体中文](README.zh.md) | [日本語](README.ja.md)

Cliente async minimalista en Rust para los endpoints no oficiales de Yahoo Finance. Es lo que [`yfinance`](https://github.com/ranaroussi/yfinance) es para Python, pero para Rust: sin API key y con pocas dependencias (`tokio`, `reqwest`, `serde`, `chrono`).

> **Aviso:** rohoo no está afiliada ni respaldada por Yahoo. Usa endpoints **no oficiales y sin documentar** que pueden cambiar o dejar de funcionar sin previo aviso, y su uso está sujeto a los términos de servicio de Yahoo. Pensada para proyectos personales y educativos; los datos no son asesoría financiera y conviene verificarlos antes de operar. Se entrega «tal cual» (ver [LICENSE](LICENSE)).

## Instalación

```toml
[dependencies]
rohoo = "0.1"
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

Requiere Rust 1.88 o superior.

### Features

Por defecto se activa todo. Para compilar solo lo que usas, desactiva los defaults y elige features:

```toml
# Indicadores técnicos sobre tus propias velas: sin red, sin TLS, sin tokio.
rohoo = { version = "0.1", default-features = false, features = ["indicators"] }

# Solo históricos y cotizaciones.
rohoo = { version = "0.1", default-features = false, features = ["rustls-tls", "chart", "quote"] }
```

| Feature | Activa |
|---|---|
| `client` | `Client`, reintentos, limitador de ritmo, hooks, `get_json` / `post_json`, módulo `json` |
| `chart`, `quote`, `timeseries`, `screener` | El endpoint de su nombre (cada uno activa `client`) |
| `info` | `Client::info` (activa `timeseries` por el PEG trailing) |
| `indicators` | Indicadores técnicos y métricas de riesgo (cálculo puro, sin red) |
| `rustls-tls` (default), `native-tls` | Backend TLS. Sin uno de los dos, `client` solo habla http |

## Uso rápido

```rust
use rohoo::{closes, rsi, ChartParams, Client};

#[tokio::main]
async fn main() -> rohoo::Result<()> {
    let client = Client::builder().lazy_bootstrap().build().await?;

    // Un año de velas diarias ajustadas por dividendos y splits, y un indicador.
    let res = client.chart_range("AAPL", &ChartParams::with_range("1y", "1d")).await?;
    let bars = res.auto_adjusted();
    let rsi14 = rsi(&closes(&bars), 14);
    println!("{} velas, último RSI14 {:.1}", bars.len(), rsi14[rsi14.len() - 1]);

    // Cotizaciones actuales de varios símbolos.
    for q in client.quotes(&["AAPL", "MSFT", "BTC-USD"]).await? {
        println!("{} {} {}", q.symbol, q.price, q.currency);
    }
    Ok(())
}
```

## Qué hace

| Quiero… | Uso |
|---|---|
| Histórico de precios (OHLCV) | `chart_range`, luego `auto_adjusted()` para precios ajustados o `monthly()` para una serie mensual |
| Precios actuales de muchos símbolos | `quotes` (`quotes_partial` conserva los lotes que sí llegaron) |
| Datos de la empresa (estilo `Ticker.info`) | `info` |
| Estados financieros | `fundamentals_timeseries` + `timeseries_points` |
| Buscar instrumentos por criterio | `screen`, `screen_predefined` y el constructor de consultas de `rohoo::screener` |
| Indicadores técnicos | `rsi`, `macd`, `sma`, `ema`, `bollinger`, `atr`, `adx`, `mfi`... o `compute_indicators` para el conjunto completo |
| Métricas de riesgo | `returns`, `volatility`, `max_drawdown` |
| Muchos símbolos a la vez | `parallel_map` + `ClientBuilder::limiter(IntervalLimiter::new(..))` |
| Cualquier otro endpoint de Yahoo | `get_json`, `post_json` |

Acciones (`AAPL`), ETF (`SPY`), índices (`^VIX`), monedas (`CLP=X`) y cripto (`BTC-USD`) funcionan igual.

Los errores se distinguen con `Error::is_not_found()` (símbolo inexistente o deslistado), `Error::is_rate_limit()` (Yahoo te está limitando) y `Error::is_unauthorized()`; `Error::status()` devuelve el error HTTP si lo hubo.

## Notas de diseño

- **Async.** Las llamadas son `async fn` sobre `tokio`; se cancelan soltando el futuro (o con `tokio::time::timeout`). `Client::with_retry_policy` devuelve un cliente que comparte la misma sesión pero reintenta distinto.
- **Zonas horarias** vienen de `chrono-tz`, que incluye la base IANA: no hace falta configurar nada en Windows.
- **Idiomas.** Los mensajes de error y las señales de los indicadores salen en inglés (por defecto), español, chino y japonés: `Client::builder().lang(Lang::Zh)`. Ver [docs/api.es.md](docs/api.es.md#idiomas).
- **Señales tipadas.** `IndicatorSet` usa `Option<Cross>`, `Option<RsiSignal>` y `Option<BbSignal>`; su `Display` da un texto legible.

## Documentación

Referencia completa de cada feature, tipo y función: [docs/api.es.md](docs/api.es.md).

## Tests

```bash
cargo test
```

No necesitan red: usan un servidor Yahoo falso local (`wiremock`) y respuestas grabadas del Yahoo real (`tests/testdata/`). Los indicadores se contrastan con valores de referencia precalculados (`tests/golden.rs`).

## Licencia

[MIT](LICENSE)
