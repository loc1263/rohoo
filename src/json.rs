// Utilidades para recorrer el JSON dinámico de Yahoo (valores {"raw", "fmt"}, rutas, conversiones).
// Autor: Luis Oyanader C + Claude
// Fecha: 2026-12-17

use chrono::{DateTime, Utc};
use serde_json::Value;

pub fn raw_value(v: &Value) -> Value {
    match v {
        Value::Object(m) => m.get("raw").cloned().unwrap_or(Value::Null),
        other => other.clone(),
    }
}

pub fn get_path<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().try_fold(v, |cur, k| cur.as_object()?.get(*k))
}

pub fn as_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

pub fn as_i64(v: &Value) -> Option<i64> {
    as_f64(v).map(|f| f as i64)
}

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

pub fn epoch_to_date(v: &Value) -> String {
    from_epoch(v).map_or_else(String::new, |t| t.format("%Y-%m-%d").to_string())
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
    }
}
