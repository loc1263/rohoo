// get_json / post_json: GET y POST autenticados a endpoints de Yahoo que la librería no cubre.
// Autor: Luis Oyanader C + Claude
// Fecha: 2026-12-17

use reqwest::Method;
use serde::Serialize;
use url::Url;

use crate::client::Client;
use crate::error::{Error, Result};
use crate::transport::BodyCheck;
use crate::util::encode_query;

impl Client {
    /// GET autenticado (cookie + crumb) a un endpoint de Yahoo Finance que
    /// rohoo no cubre; devuelve el cuerpo tal cual.
    ///
    /// `path` es relativo al host del cliente (p. ej. `"/v7/finance/quote"`) o
    /// una URL absoluta. `query` se agrega a la query y el crumb vigente se
    /// agrega como `crumb` en cada intento, reemplazando cualquier `crumb` de
    /// `query`. Usa la misma sesión y política de reintentos que el resto de
    /// los métodos. Una respuesta distinta de 200 se devuelve como
    /// [`Error::Status`].
    pub async fn get_json(&self, path: &str, query: &[(&str, &str)]) -> Result<Vec<u8>> {
        self.authed_request(Method::GET, path, query, None, None).await
    }

    /// [`get_json`](Self::get_json) con método POST: `body` se serializa a JSON
    /// y se manda con `Content-Type: application/json`; sin cuerpo si es `None`.
    pub async fn post_json<B: Serialize + ?Sized>(
        &self,
        path: &str,
        query: &[(&str, &str)],
        body: Option<&B>,
    ) -> Result<Vec<u8>> {
        let raw = body
            .map(|b| serde_json::to_vec(b))
            .transpose()
            .map_err(|e| Error::Parse(format!("rohoo: cuerpo de {path}: {e}")))?;
        self.authed_request(Method::POST, path, query, raw.as_deref(), None)
            .await
    }

    /// `get_json`/`post_json` con un check opcional del cuerpo (ver `do_authed_check`).
    pub(crate) async fn authed_request(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, &str)],
        body: Option<&[u8]>,
        check: Option<BodyCheck<'_>>,
    ) -> Result<Vec<u8>> {
        let (endpoint, base) = self.resolve(path, query)?;
        self.ensure_crumb()
            .await
            .map_err(|e| Error::context(format!("rohoo: {endpoint}"), e))?;
        let build = || {
            let crumb = self.crumb();
            let pairs = base
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .chain(std::iter::once(("crumb", crumb.as_str())));
            format!("{endpoint}?{}", encode_query(pairs))
        };
        self.do_authed_check(&method, &build, body, check).await
    }

    /// Arma la URL sin query de `path` y une la query que traiga con `query`
    /// (la de `query` gana); el crumb de cualquiera de las dos se descarta.
    fn resolve(&self, path: &str, query: &[(&str, &str)]) -> Result<(String, Vec<(String, String)>)> {
        let full = if path.starts_with("http://") || path.starts_with("https://") {
            path.to_string()
        } else if path.starts_with('/') {
            format!("{}{path}", self.base_url())
        } else {
            format!("{}/{path}", self.base_url())
        };
        let mut u = match Url::parse(&full) {
            Ok(u) if u.host_str().is_some() => u,
            _ => return Err(Error::InvalidParams(format!("rohoo: ruta inválida {path:?}"))),
        };
        let mut pairs: Vec<(String, String)> = u
            .query_pairs()
            .into_owned()
            .filter(|(k, _)| k != "crumb" && !query.iter().any(|(qk, _)| qk == k))
            .collect();
        pairs.extend(
            query
                .iter()
                .filter(|(k, _)| *k != "crumb")
                .map(|(k, v)| (k.to_string(), v.to_string())),
        );
        u.set_query(None);
        u.set_fragment(None);
        Ok((u.to_string(), pairs))
    }
}
