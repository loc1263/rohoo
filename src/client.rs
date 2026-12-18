// Client: sesión HTTP (cookie + crumb) contra Yahoo Finance y su configuración (ClientBuilder).
// Autor: Luis Oyanader C + Claude
// Fecha: 2026-12-17

use std::sync::{Arc, RwLock};
use std::time::Duration;

use futures_util::future::BoxFuture;
use url::Url;

use crate::error::{Error, Result};
use crate::hooks::RequestEvent;
use crate::limiter::Limiter;
use crate::retry::RetryPolicy;

pub(crate) const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0 Safari/537.36";

/// Host de quoteSummary, fundamentals-timeseries, chart y getcrumb.
pub(crate) const DEFAULT_BASE_URL: &str = "https://query2.finance.yahoo.com";

/// Fija la cookie de sesión antes de pedir el crumb.
pub(crate) const DEFAULT_CONSENT_URL: &str = "https://fc.yahoo.com";

pub(crate) type RequestHook = Arc<dyn for<'a> Fn(&RequestEvent<'a>) + Send + Sync>;
pub(crate) type Sleeper = Arc<dyn Fn(Duration) -> BoxFuture<'static, ()> + Send + Sync>;

pub(crate) struct Config {
    pub(crate) base_url: String,
    pub(crate) consent_url: String,
    pub(crate) user_agent: String,
    pub(crate) retry: RetryPolicy,
    pub(crate) limiter: Option<Arc<dyn Limiter>>,
    pub(crate) request_hook: Option<RequestHook>,
    pub(crate) sleeper: Option<Sleeper>,
}

struct Inner {
    http: reqwest::Client,
    cfg: Config,
    crumb: RwLock<String>,
    /// Serializa el bootstrap perezoso.
    boot: tokio::sync::Mutex<()>,
}

/// Sesión HTTP (cookies + crumb) para hablar con los endpoints no oficiales de
/// Yahoo Finance.
///
/// Es barato de clonar (comparte la sesión) y seguro entre tareas: conviene
/// uno solo por proceso.
#[derive(Clone)]
pub struct Client {
    inner: Arc<Inner>,
    retry_override: Option<Arc<RetryPolicy>>,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client")
            .field("base_url", &self.inner.cfg.base_url)
            .finish_non_exhaustive()
    }
}

/// Configura y crea un [`Client`].
pub struct ClientBuilder {
    http: Option<reqwest::Client>,
    base_url: Option<String>,
    consent_url: Option<String>,
    user_agent: Option<String>,
    retry: Option<RetryPolicy>,
    lazy: bool,
    limiter: Option<Arc<dyn Limiter>>,
    request_hook: Option<RequestHook>,
    sleeper: Option<Sleeper>,
}

impl ClientBuilder {
    /// Usa `http` para todas las requests. Debe haberse creado con
    /// `cookie_store(true)`: el crumb depende de las cookies de la sesión.
    pub fn http_client(mut self, http: reqwest::Client) -> Self {
        self.http = Some(http);
        self
    }

    /// Cambia el host de chart, quoteSummary, fundamentals-timeseries y
    /// getcrumb (por defecto `https://query2.finance.yahoo.com`), p. ej. a
    /// `https://query1.finance.yahoo.com` o a un servidor de prueba.
    pub fn base_url(mut self, url: impl Into<String>) -> Self {
        self.base_url = Some(url.into());
        self
    }

    /// Cambia la URL que fija la cookie de sesión (por defecto `https://fc.yahoo.com`).
    pub fn consent_url(mut self, url: impl Into<String>) -> Self {
        self.consent_url = Some(url.into());
        self
    }

    /// Cambia el header `User-Agent` de todas las requests.
    pub fn user_agent(mut self, ua: impl Into<String>) -> Self {
        self.user_agent = Some(ua.into());
        self
    }

    /// Reemplaza la política de reintentos por defecto.
    pub fn retry_policy(mut self, p: RetryPolicy) -> Self {
        self.retry = Some(p);
        self
    }

    /// `build` no hace ninguna request: el bootstrap de cookie + crumb corre la
    /// primera vez que un endpoint lo necesita o tras un HTTP 401. Chart nunca
    /// lo exige.
    pub fn lazy_bootstrap(mut self) -> Self {
        self.lazy = true;
        self
    }

    /// Espera a `l` antes de CADA request HTTP (incluidos los reintentos y el
    /// bootstrap), para espaciar el tráfico hacia Yahoo.
    pub fn limiter(mut self, l: impl Limiter + 'static) -> Self {
        self.limiter = Some(Arc::new(l));
        self
    }

    /// Llama a `f` después de CADA request HTTP (incluidos los reintentos y el
    /// bootstrap). Debe ser rápida y segura entre hilos.
    pub fn request_hook<F>(mut self, f: F) -> Self
    where
        F: for<'a> Fn(&RequestEvent<'a>) + Send + Sync + 'static,
    {
        self.request_hook = Some(Arc::new(f));
        self
    }

    /// Reemplaza la espera entre reintentos (para verificar los retardos en
    /// tests sin esperar).
    #[doc(hidden)]
    pub fn sleeper<F>(mut self, f: F) -> Self
    where
        F: Fn(Duration) -> BoxFuture<'static, ()> + Send + Sync + 'static,
    {
        self.sleeper = Some(Arc::new(f));
        self
    }

    /// Crea el cliente; salvo con [`lazy_bootstrap`](Self::lazy_bootstrap),
    /// obtiene antes la cookie de sesión y el crumb.
    pub async fn build(self) -> Result<Client> {
        let base_url = match self.base_url {
            Some(u) => {
                let u = u.trim_end_matches('/').to_string();
                match Url::parse(&u) {
                    Ok(p) if p.host_str().is_some() => u,
                    _ => return Err(Error::InvalidParams(format!("rohoo: base URL inválida {u:?}"))),
                }
            }
            None => DEFAULT_BASE_URL.to_string(),
        };
        let http = match self.http {
            Some(h) => h,
            None => reqwest::Client::builder()
                .cookie_store(true)
                .timeout(Duration::from_secs(20))
                .build()?,
        };
        let client = Client {
            inner: Arc::new(Inner {
                http,
                cfg: Config {
                    base_url,
                    consent_url: self
                        .consent_url
                        .unwrap_or_else(|| DEFAULT_CONSENT_URL.to_string()),
                    user_agent: self.user_agent.unwrap_or_else(|| USER_AGENT.to_string()),
                    retry: self.retry.unwrap_or_default(),
                    limiter: self.limiter,
                    request_hook: self.request_hook,
                    sleeper: self.sleeper,
                },
                crumb: RwLock::new(String::new()),
                boot: tokio::sync::Mutex::new(()),
            }),
            retry_override: None,
        };
        if !self.lazy {
            client.bootstrap().await.map_err(|e| Error::context("rohoo", e))?;
        }
        Ok(client)
    }
}

impl Client {
    /// Crea un cliente ya autenticado (cookie de sesión + crumb) con la
    /// configuración por defecto. Equivale a `Client::builder().build()`.
    pub async fn new() -> Result<Client> {
        Self::builder().build().await
    }

    /// Empieza a configurar un cliente.
    pub fn builder() -> ClientBuilder {
        ClientBuilder {
            http: None,
            base_url: None,
            consent_url: None,
            user_agent: None,
            retry: None,
            lazy: false,
            limiter: None,
            request_hook: None,
            sleeper: None,
        }
    }

    /// Un cliente que comparte la sesión con este pero usa `p` en lugar de la
    /// política de reintentos del cliente: por ejemplo, reintentos pacientes en
    /// un proceso batch y ninguna espera larga dentro de un request web.
    pub fn with_retry_policy(&self, p: RetryPolicy) -> Client {
        Client {
            inner: self.inner.clone(),
            retry_override: Some(Arc::new(p)),
        }
    }

    pub(crate) fn cfg(&self) -> &Config {
        &self.inner.cfg
    }

    pub(crate) fn http(&self) -> &reqwest::Client {
        &self.inner.http
    }

    pub(crate) fn base_url(&self) -> &str {
        &self.inner.cfg.base_url
    }

    pub(crate) fn retry_policy(&self) -> RetryPolicy {
        match &self.retry_override {
            Some(p) => (**p).clone().normalized(),
            None => self.inner.cfg.retry.clone().normalized(),
        }
    }

    pub(crate) fn crumb(&self) -> String {
        self.inner.crumb.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Obtiene la cookie de sesión y el "crumb" que exigen las APIs de
    /// query1/query2.finance.yahoo.com desde 2024.
    pub(crate) async fn bootstrap(&self) -> Result<()> {
        // La visita a fc.yahoo.com suele responder 404, pero fija la cookie necesaria.
        let _ = self.do_get(&self.inner.cfg.consent_url).await;

        let url = format!("{}/v1/test/getcrumb", self.base_url());
        let body = self
            .do_get(&url)
            .await
            .map_err(|e| Error::context("no se pudo obtener crumb de Yahoo Finance", e))?;
        let crumb = String::from_utf8_lossy(&body).trim().to_string();
        if crumb.is_empty() || crumb.contains("<html") {
            return Err(Error::Parse(format!("respuesta de crumb inválida: {crumb:?}")));
        }
        *self.inner.crumb.write().unwrap_or_else(|e| e.into_inner()) = crumb;
        Ok(())
    }

    /// Hace el bootstrap si todavía no hay crumb (solo ocurre con
    /// `lazy_bootstrap`). Varias tareas que llegan a la vez esperan al mismo
    /// bootstrap en lugar de repetirlo.
    pub(crate) async fn ensure_crumb(&self) -> Result<()> {
        if !self.crumb().is_empty() {
            return Ok(());
        }
        let _guard = self.inner.boot.lock().await;
        if !self.crumb().is_empty() {
            return Ok(());
        }
        self.bootstrap().await
    }
}
