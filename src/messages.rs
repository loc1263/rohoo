// Catálogo de mensajes de error en inglés, español, chino y japonés.
// Autor: Luis Oyanader C + Claude
// Fecha: 2026-12-18

use crate::lang::Lang;

pub(crate) enum Msg<'a> {
    #[cfg(feature = "chart")]
    ChartRangeXorDates,
    #[cfg(feature = "chart")]
    ChartEndNotAfterStart {
        end: &'a str,
        start: &'a str,
    },
    #[cfg(feature = "chart")]
    ChartEndNeedsStart,
    #[cfg(feature = "chart")]
    ChartMissingRange,
    #[cfg(feature = "chart")]
    ChartError {
        ticker: &'a str,
        msg: &'a str,
    },
    #[cfg(feature = "chart")]
    ChartApi {
        ticker: &'a str,
        msg: &'a str,
    },
    #[cfg(feature = "chart")]
    ChartParse {
        ticker: &'a str,
    },
    #[cfg(feature = "chart")]
    ChartEmpty {
        ticker: &'a str,
    },
    #[cfg(feature = "chart")]
    ChartNoDailyBars {
        ticker: &'a str,
        start: &'a str,
        end: &'a str,
    },
    #[cfg(feature = "info")]
    QuoteSummaryApi {
        ticker: &'a str,
        detail: &'a str,
    },
    #[cfg(feature = "info")]
    QuoteSummaryContext {
        ticker: &'a str,
    },
    #[cfg(feature = "info")]
    QuoteSummaryParse {
        ticker: &'a str,
        err: &'a str,
    },
    #[cfg(feature = "timeseries")]
    TimeseriesParse {
        ticker: &'a str,
        err: &'a str,
    },
    #[cfg(any(feature = "quote", feature = "screener"))]
    FinanceApi {
        what: &'a str,
        msg: &'a str,
    },
    #[cfg(any(feature = "quote", feature = "screener"))]
    ResponseParse {
        what: &'a str,
        err: &'a str,
    },
    RequestBody {
        path: &'a str,
        err: &'a str,
    },
    InvalidBaseUrl {
        url: &'a str,
    },
    InvalidPath {
        path: &'a str,
    },
    CrumbFetch,
    CrumbInvalid {
        crumb: &'a str,
    },
    ReauthFailed,
    #[cfg(feature = "screener")]
    ScreenerEmptyQuery,
    #[cfg(feature = "screener")]
    ScreenerNeedsQuery,
    #[cfg(feature = "screener")]
    ScreenerMissingId,
    #[cfg(feature = "screener")]
    ScreenSizeTooBig {
        max: usize,
        size: usize,
    },
    #[cfg(feature = "screener")]
    ScreenEmptyResponse {
        what: &'a str,
    },
    Exhausted {
        attempts: u32,
    },
    RateLimitExhausted {
        retries: u32,
    },
}

impl Msg<'_> {
    pub(crate) fn text(&self, lang: Lang) -> String {
        use Lang::{En, Es, Ja, Zh};
        match self {
            #[cfg(feature = "chart")]
            Msg::ChartRangeXorDates => match lang {
                En => "ChartParams: range and start/end are mutually exclusive".into(),
                Es => "ChartParams: range y start/end son excluyentes".into(),
                Zh => "ChartParams：range 与 start/end 不能同时使用".into(),
                Ja => "ChartParams: range と start/end は同時に指定できません".into(),
            },
            #[cfg(feature = "chart")]
            Msg::ChartEndNotAfterStart { end, start } => match lang {
                En => format!("ChartParams: end ({end}) must be later than start ({start})"),
                Es => format!("ChartParams: end ({end}) debe ser posterior a start ({start})"),
                Zh => format!("ChartParams：end（{end}）必须晚于 start（{start}）"),
                Ja => format!("ChartParams: end（{end}）は start（{start}）より後でなければなりません"),
            },
            #[cfg(feature = "chart")]
            Msg::ChartEndNeedsStart => match lang {
                En => "ChartParams: end requires start".into(),
                Es => "ChartParams: end requiere start".into(),
                Zh => "ChartParams：指定 end 时必须同时指定 start".into(),
                Ja => "ChartParams: end を指定する場合は start も必要です".into(),
            },
            #[cfg(feature = "chart")]
            Msg::ChartMissingRange => match lang {
                En => "ChartParams: range or start is missing".into(),
                Es => "ChartParams: falta range o start".into(),
                Zh => "ChartParams：缺少 range 或 start".into(),
                Ja => "ChartParams: range または start が指定されていません".into(),
            },
            #[cfg(feature = "chart")]
            Msg::ChartError { ticker, msg } => match lang {
                En => format!("rohoo: chart for {ticker}: {msg}"),
                Es => format!("rohoo: chart de {ticker}: {msg}"),
                Zh => format!("rohoo: {ticker} 的 chart：{msg}"),
                Ja => format!("rohoo: {ticker} の chart: {msg}"),
            },
            #[cfg(feature = "chart")]
            Msg::ChartApi { ticker, msg } => match lang {
                En => format!("rohoo: chart for {ticker} returned an error: {msg}"),
                Es => format!("rohoo: chart de {ticker} devolvió error: {msg}"),
                Zh => format!("rohoo: {ticker} 的 chart 返回错误：{msg}"),
                Ja => format!("rohoo: {ticker} の chart がエラーを返しました: {msg}"),
            },
            #[cfg(feature = "chart")]
            Msg::ChartParse { ticker } => match lang {
                En => format!("rohoo: could not parse chart for {ticker}"),
                Es => format!("rohoo: no se pudo parsear chart de {ticker}"),
                Zh => format!("rohoo: 无法解析 {ticker} 的 chart 响应"),
                Ja => format!("rohoo: {ticker} の chart を解析できませんでした"),
            },
            #[cfg(feature = "chart")]
            Msg::ChartEmpty { ticker } => match lang {
                En => format!("rohoo: empty chart response for {ticker}"),
                Es => format!("rohoo: respuesta de chart vacía para {ticker}"),
                Zh => format!("rohoo: {ticker} 的 chart 响应为空"),
                Ja => format!("rohoo: {ticker} の chart 応答が空です"),
            },
            #[cfg(feature = "chart")]
            Msg::ChartNoDailyBars { ticker, start, end } => match lang {
                En => format!("rohoo: chart for {ticker} has no daily bars between {start} and {end}"),
                Es => format!("rohoo: chart de {ticker} sin barras diarias entre {start} y {end}"),
                Zh => format!("rohoo: {ticker} 的 chart 在 {start} 至 {end} 之间没有日线数据"),
                Ja => format!("rohoo: {ticker} の chart に {start} から {end} までの日足がありません"),
            },
            #[cfg(feature = "info")]
            Msg::QuoteSummaryApi { ticker, detail } => match lang {
                En => format!("rohoo: quoteSummary for {ticker} returned an error: {detail}"),
                Es => format!("rohoo: quoteSummary de {ticker} devolvió error: {detail}"),
                Zh => format!("rohoo: {ticker} 的 quoteSummary 返回错误：{detail}"),
                Ja => format!("rohoo: {ticker} の quoteSummary がエラーを返しました: {detail}"),
            },
            #[cfg(feature = "info")]
            Msg::QuoteSummaryContext { ticker } => match lang {
                En => format!("rohoo: quoteSummary for {ticker}"),
                Es => format!("rohoo: quoteSummary de {ticker}"),
                Zh => format!("rohoo: {ticker} 的 quoteSummary"),
                Ja => format!("rohoo: {ticker} の quoteSummary"),
            },
            #[cfg(feature = "info")]
            Msg::QuoteSummaryParse { ticker, err } => match lang {
                En => format!("rohoo: could not parse quoteSummary for {ticker}: {err}"),
                Es => format!("rohoo: no se pudo parsear quoteSummary de {ticker}: {err}"),
                Zh => format!("rohoo: 无法解析 {ticker} 的 quoteSummary：{err}"),
                Ja => format!("rohoo: {ticker} の quoteSummary を解析できませんでした: {err}"),
            },
            #[cfg(feature = "timeseries")]
            Msg::TimeseriesParse { ticker, err } => match lang {
                En => format!("rohoo: could not parse fundamentals-timeseries for {ticker}: {err}"),
                Es => format!("rohoo: no se pudo parsear fundamentals-timeseries de {ticker}: {err}"),
                Zh => format!("rohoo: 无法解析 {ticker} 的 fundamentals-timeseries：{err}"),
                Ja => format!("rohoo: {ticker} の fundamentals-timeseries を解析できませんでした: {err}"),
            },
            #[cfg(any(feature = "quote", feature = "screener"))]
            Msg::FinanceApi { what, msg } => match lang {
                En => format!("rohoo: {what} returned an error: {msg}"),
                Es => format!("rohoo: {what} devolvió error: {msg}"),
                Zh => format!("rohoo: {what} 返回错误：{msg}"),
                Ja => format!("rohoo: {what} がエラーを返しました: {msg}"),
            },
            #[cfg(any(feature = "quote", feature = "screener"))]
            Msg::ResponseParse { what, err } => match lang {
                En => format!("rohoo: could not parse the {what} response: {err}"),
                Es => format!("rohoo: no se pudo parsear la respuesta de {what}: {err}"),
                Zh => format!("rohoo: 无法解析 {what} 的响应：{err}"),
                Ja => format!("rohoo: {what} の応答を解析できませんでした: {err}"),
            },
            Msg::RequestBody { path, err } => match lang {
                En => format!("rohoo: could not serialize the body for {path}: {err}"),
                Es => format!("rohoo: no se pudo serializar el cuerpo de {path}: {err}"),
                Zh => format!("rohoo: 无法序列化 {path} 的请求体：{err}"),
                Ja => format!("rohoo: {path} のリクエストボディをシリアライズできませんでした: {err}"),
            },
            Msg::InvalidBaseUrl { url } => match lang {
                En => format!("rohoo: invalid base URL {url}"),
                Es => format!("rohoo: base URL inválida {url}"),
                Zh => format!("rohoo: 无效的 base URL {url}"),
                Ja => format!("rohoo: base URL が無効です {url}"),
            },
            Msg::InvalidPath { path } => match lang {
                En => format!("rohoo: invalid path {path}"),
                Es => format!("rohoo: ruta inválida {path}"),
                Zh => format!("rohoo: 无效的路径 {path}"),
                Ja => format!("rohoo: パスが無効です {path}"),
            },
            Msg::CrumbFetch => match lang {
                En => "could not fetch the Yahoo Finance crumb".into(),
                Es => "no se pudo obtener crumb de Yahoo Finance".into(),
                Zh => "无法获取 Yahoo Finance 的 crumb".into(),
                Ja => "Yahoo Finance の crumb を取得できませんでした".into(),
            },
            Msg::CrumbInvalid { crumb } => match lang {
                En => format!("invalid crumb response: {crumb}"),
                Es => format!("respuesta de crumb inválida: {crumb}"),
                Zh => format!("crumb 响应无效：{crumb}"),
                Ja => format!("crumb の応答が無効です: {crumb}"),
            },
            Msg::ReauthFailed => match lang {
                En => "rohoo: re-authentication after HTTP 401 failed".into(),
                Es => "rohoo: re-autenticación tras HTTP 401 falló".into(),
                Zh => "rohoo: 收到 HTTP 401 后重新认证失败".into(),
                Ja => "rohoo: HTTP 401 後の再認証に失敗しました".into(),
            },
            #[cfg(feature = "screener")]
            Msg::ScreenerEmptyQuery => match lang {
                En => "rohoo: empty query in the screener".into(),
                Es => "rohoo: query vacía en el screener".into(),
                Zh => "rohoo: screener 中的 Query 为空".into(),
                Ja => "rohoo: screener の Query が空です".into(),
            },
            #[cfg(feature = "screener")]
            Msg::ScreenerNeedsQuery => match lang {
                En => "rohoo: the screener needs a Query".into(),
                Es => "rohoo: el screener necesita una Query".into(),
                Zh => "rohoo: screener 需要提供 Query".into(),
                Ja => "rohoo: screener には Query が必要です".into(),
            },
            #[cfg(feature = "screener")]
            Msg::ScreenerMissingId => match lang {
                En => "rohoo: the predefined screener id is missing".into(),
                Es => "rohoo: falta el id del screener predefinido".into(),
                Zh => "rohoo: 缺少预定义 screener 的 id".into(),
                Ja => "rohoo: 定義済み screener の id がありません".into(),
            },
            #[cfg(feature = "screener")]
            Msg::ScreenSizeTooBig { max, size } => match lang {
                En => {
                    format!("rohoo: Yahoo limits the screener to {max} results per page (requested: {size})")
                }
                Es => {
                    format!("rohoo: Yahoo limita el screener a {max} resultados por página (pedido: {size})")
                }
                Zh => format!("rohoo: Yahoo 限制 screener 每页最多 {max} 条结果（请求了 {size} 条）"),
                Ja => format!(
                    "rohoo: Yahoo は screener を 1 ページ {max} 件までに制限しています（要求: {size} 件）"
                ),
            },
            #[cfg(feature = "screener")]
            Msg::ScreenEmptyResponse { what } => match lang {
                En => format!("rohoo: {what}: the screener response has no results"),
                Es => format!("rohoo: {what}: respuesta del screener sin resultados"),
                Zh => format!("rohoo: {what}：screener 响应中没有结果"),
                Ja => format!("rohoo: {what}: screener の応答に結果がありません"),
            },
            Msg::Exhausted { attempts } => match lang {
                En => format!("all {attempts} attempts failed"),
                Es => format!("agotados {attempts} intentos"),
                Zh => format!("已用尽 {attempts} 次尝试"),
                Ja => format!("{attempts} 回の試行をすべて使い果たしました"),
            },
            Msg::RateLimitExhausted { retries } => match lang {
                En => format!("rate limit: {retries} retries exhausted"),
                Es => format!("rate limit: agotados {retries} reintentos"),
                Zh => format!("频率限制：已用尽 {retries} 次重试"),
                Ja => format!("レート制限: {retries} 回の再試行をすべて使い果たしました"),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "chart")]
    #[test]
    fn every_language_renders_a_distinct_text_with_its_arguments() {
        let texts: Vec<String> = Lang::ALL
            .iter()
            .map(|l| {
                Msg::ChartNoDailyBars {
                    ticker: "AAPL",
                    start: "2024-01-01",
                    end: "2024-02-01",
                }
                .text(*l)
            })
            .collect();
        for t in &texts {
            assert!(
                t.contains("AAPL") && t.contains("2024-01-01") && t.contains("2024-02-01"),
                "{t}"
            );
        }
        for (i, a) in texts.iter().enumerate() {
            assert!(texts[i + 1..].iter().all(|b| a != b), "{texts:?}");
        }
    }

    #[test]
    fn counters_appear_in_every_language() {
        for l in Lang::ALL {
            assert!(Msg::Exhausted { attempts: 4 }.text(l).contains('4'));
            assert!(Msg::RateLimitExhausted { retries: 7 }.text(l).contains('7'));
        }
    }
}
