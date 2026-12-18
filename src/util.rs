// Helpers internos de URL: escape de segmentos de ruta y armado de query strings.
// Autor: Luis Oyanader C + Claude
// Fecha: 2026-12-17

#[cfg(any(feature = "chart", feature = "timeseries"))]
use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};

#[cfg(any(feature = "chart", feature = "timeseries"))]
/// Igual que el escape de segmento de ruta de Go: deja sin escapar los
/// caracteres sin reservar y `$&+=:@`.
const PATH_SEGMENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~')
    .remove(b'$')
    .remove(b'&')
    .remove(b'+')
    .remove(b'=')
    .remove(b':')
    .remove(b'@');

#[cfg(any(feature = "chart", feature = "timeseries"))]
pub(crate) fn path_escape(s: &str) -> String {
    utf8_percent_encode(s, PATH_SEGMENT).to_string()
}

pub(crate) fn encode_query<'a, I>(pairs: I) -> String
where
    I: IntoIterator<Item = (&'a str, &'a str)>,
{
    let mut ser = url::form_urlencoded::Serializer::new(String::new());
    for (k, v) in pairs {
        ser.append_pair(k, v);
    }
    ser.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(any(feature = "chart", feature = "timeseries"))]
    #[test]
    fn escapes_path_segments() {
        assert_eq!(path_escape("AAPL"), "AAPL");
        assert_eq!(path_escape("^VIX"), "%5EVIX");
        assert_eq!(path_escape("CLP=X"), "CLP=X");
        assert_eq!(path_escape("BTC-USD"), "BTC-USD");
        assert_eq!(path_escape("A/B C"), "A%2FB%20C");
    }

    #[test]
    fn encodes_queries() {
        assert_eq!(encode_query([("a", "1,2"), ("b", "x y")]), "a=1%2C2&b=x+y");
    }
}
