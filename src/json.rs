// Utilidades para recorrer el JSON dinámico de Yahoo (valores {"raw", "fmt"}, rutas, conversiones).
// Autor: Luis Oyanader C + Claude
// Fecha: 2026-12-17

use chrono::{DateTime, NaiveDate, Utc};
use chrono_tz::Tz;
use serde_json::{Map, Value};

/// Extrae el campo `raw` de los objetos `{"raw": x, "fmt": "..."}` que usa Yahoo
/// para casi todos los números; un escalar se devuelve tal cual. Un objeto sin
/// `raw` equivale a `Null`.
pub fn raw_value(v: &Value) -> Value {
    match v {
        Value::Object(m) => m.get("raw").cloned().unwrap_or(Value::Null),
        other => other.clone(),
    }
}

/// Navega un árbol JSON siguiendo `keys`; `None` si alguna clave no existe o
/// el nodo intermedio no es un objeto.
pub fn get_path<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().try_fold(v, |cur, k| cur.as_object()?.get(*k))
}

/// Valor `raw` de un campo de un módulo plano, p. ej. `field(summary_detail, "trailingPE")`.
pub fn field(m: &Map<String, Value>, key: &str) -> Value {
    m.get(key).map(raw_value).unwrap_or(Value::Null)
}

/// Convierte a `f64` un número o un string numérico; `None` en otro caso.
/// Para los objetos `{raw, fmt}` hay que aplicar antes [`raw_value`].
pub fn as_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

/// [`as_f64`] truncado a `i64` (útil para timestamps Unix).
pub fn as_i64(v: &Value) -> Option<i64> {
    as_f64(v).map(|f| f as i64)
}

/// Convierte a texto: strings tal cual, números sin notación exponencial,
/// booleanos como `true`/`false`, `Null` como cadena vacía y el resto en JSON.
pub fn as_string(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Number(n) => match n.as_f64() {
            Some(f) if n.is_f64() => f.to_string(),
            _ => n.to_string(),
        },
        Value::Bool(b) => b.to_string(),
        other => other.to_string(),
    }
}

fn from_epoch(v: &Value) -> Option<DateTime<Utc>> {
    DateTime::from_timestamp(as_i64(v)?, 0)
}

/// Timestamp Unix (segundos) a `YYYY-MM-DD` en UTC; vacío si no es un número.
pub fn epoch_to_date(v: &Value) -> String {
    from_epoch(v).map_or_else(String::new, |t| t.format("%Y-%m-%d").to_string())
}

/// Timestamp Unix a `YYYY-MM-DD HH:MM:SS+HH:MM` en la zona `tz` (UTC si es
/// `None`). Pensada para America/New_York, la zona de las fechas de resultados.
pub fn epoch_to_datetime(v: &Value, tz: Option<Tz>) -> String {
    let Some(t) = from_epoch(v) else {
        return String::new();
    };
    let fmt = "%Y-%m-%d %H:%M:%S%:z";
    match tz {
        Some(tz) => t.with_timezone(&tz).format(fmt).to_string(),
        None => t.format(fmt).to_string(),
    }
}

/// `YYYY-MM-DD 00:00:00` para columnas de período de estados financieros.
pub fn epoch_to_midnight(v: &Value) -> String {
    date_string_to_midnight(&epoch_to_date(v))
}

/// Agrega ` 00:00:00` a una fecha `YYYY-MM-DD` (vacío si `s` es vacío).
pub fn date_string_to_midnight(s: &str) -> String {
    if s.is_empty() {
        String::new()
    } else {
        format!("{s} 00:00:00")
    }
}

/// Interpreta una fecha `YYYY-MM-DD`.
pub fn parse_date_only(s: &str) -> Result<NaiveDate, chrono::ParseError> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn raw_value_unwraps_objects() {
        assert_eq!(raw_value(&json!({"raw": 1.5, "fmt": "1,5"})), json!(1.5));
        assert_eq!(raw_value(&json!({"fmt": "x"})), Value::Null);
        assert_eq!(raw_value(&json!("abc")), json!("abc"));
        assert_eq!(raw_value(&Value::Null), Value::Null);
    }

    #[test]
    fn get_path_walks_maps() {
        let v = json!({"a": {"b": {"c": 3}}});
        assert_eq!(get_path(&v, &["a", "b", "c"]), Some(&json!(3)));
        assert_eq!(get_path(&v, &["a", "x"]), None);
        assert_eq!(get_path(&v, &["a", "b", "c", "d"]), None);
        assert_eq!(get_path(&v, &[]), Some(&v));
    }

    #[test]
    fn conversions() {
        assert_eq!(as_f64(&json!(2)), Some(2.0));
        assert_eq!(as_f64(&json!("2.5")), Some(2.5));
        assert_eq!(as_f64(&json!("x")), None);
        assert_eq!(as_f64(&json!(true)), None);
        assert_eq!(as_i64(&json!(1700000000.9)), Some(1_700_000_000));
        assert_eq!(as_string(&json!(1e21)), "1000000000000000000000");
        assert_eq!(as_string(&json!(3)), "3");
        assert_eq!(as_string(&json!(0.25)), "0.25");
        assert_eq!(as_string(&json!(true)), "true");
        assert_eq!(as_string(&Value::Null), "");
    }

    #[test]
    fn epoch_formats() {
        let ts = json!(1_700_000_000);
        assert_eq!(epoch_to_date(&ts), "2023-11-14");
        assert_eq!(epoch_to_date(&json!("no")), "");
        assert_eq!(epoch_to_midnight(&ts), "2023-11-14 00:00:00");
        assert_eq!(epoch_to_datetime(&ts, None), "2023-11-14 22:13:20+00:00");
        assert_eq!(
            epoch_to_datetime(&ts, Some(chrono_tz::America::New_York)),
            "2023-11-14 17:13:20-05:00"
        );
        assert_eq!(date_string_to_midnight(""), "");
        assert_eq!(parse_date_only("2024-02-29").unwrap().to_string(), "2024-02-29");
        assert!(parse_date_only("2024-13-01").is_err());
    }
}
