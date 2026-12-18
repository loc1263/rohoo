// Client: sesión HTTP (cookie + crumb) contra Yahoo Finance y su configuración (ClientBuilder).
// Autor: Luis Oyanader C + Claude
// Fecha: 2026-12-17

use std::sync::{Arc, RwLock};
use std::time::Duration;

use futures_util::future::BoxFuture;
use url::Url;

use crate::error::{Error, Result};
use crate::hooks::RequestEvent;
use crate::lang::Lang;
use crate::limiter::Limiter;
use crate::messages::Msg;
use crate::retry::RetryPolicy;

pub(crate) const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0 Safari/537.36";

pub(crate) const DEFAULT_BASE_URL: &str = "https://query2.finance.yahoo.com";

pub(crate) const DEFAULT_CONSENT_URL: &str = "https://fc.yahoo.com";

pub(crate) type RequestHook = Arc<dyn for<'a> Fn(&RequestEvent<'a>) + Send + Sync>;
pub(crate) type Sleeper = Arc<dyn Fn(Duration) -> BoxFuture<'static, ()> + Send + Sync>;

pub(crate) struct Config {
    pub(crate) base_url: String,
    pub(crate) consent_url: String,
    pub(crate) user_agent: String,
    pub(crate) retry: RetryPolicy,
    pub(crate) lang: Lang,
    pub(crate) limiter: Option<Arc<dyn Limiter>>,
    pub(crate) request_hook: Option<RequestHook>,
    pub(crate) sleeper: Option<Sleeper>,
}

struct Inner {
    http: reqwest::Client,
    cfg: Config,
    crumb: RwLock<String>,

    boot: tokio::sync::Mutex<()>,
}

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

pub struct ClientBuilder {
    http: Option<reqwest::Client>,
    base_url: Option<String>,
    consent_url: Option<String>,
    user_agent: Option<String>,
    retry: Option<RetryPolicy>,
    lang: Lang,
    lazy: bool,
    limiter: Option<Arc<dyn Limiter>>,
    request_hook: Option<RequestHook>,
    sleeper: Option<Sleeper>,
}

impl ClientBuilder {
    pub fn http_client(mut self, http: reqwest::Client) -> Self {
        self.http = Some(http);
        self
    }

    pub fn base_url(mut self, url: impl Into<String>) -> Self {
        self.base_url = Some(url.into());
        self
    }

    pub fn consent_url(mut self, url: impl Into<String>) -> Self {
        self.consent_url = Some(url.into());
        self
    }

    pub fn user_agent(mut self, ua: impl Into<String>) -> Self {
        self.user_agent = Some(ua.into());
        self
    }

    pub fn retry_policy(mut self, p: RetryPolicy) -> Self {
        self.retry = Some(p);
        self
    }

    pub fn lang(mut self, lang: Lang) -> Self {
        self.lang = lang;
        self
    }

    pub fn lazy_bootstrap(mut self) -> Self {
        self.lazy = true;
        self
    }

    pub fn limiter(mut self, l: impl Limiter + 'static) -> Self {
        self.limiter = Some(Arc::new(l));
        self
    }

    pub fn request_hook<F>(mut self, f: F) -> Self
    where
        F: for<'a> Fn(&RequestEvent<'a>) + Send + Sync + 'static,
    {
        self.request_hook = Some(Arc::new(f));
        self
    }

    #[doc(hidden)]
    pub fn sleeper<F>(mut self, f: F) -> Self
    where
        F: Fn(Duration) -> BoxFuture<'static, ()> + Send + Sync + 'static,
    {
        self.sleeper = Some(Arc::new(f));
        self
    }

    pub async fn build(self) -> Result<Client> {
        let base_url = match self.base_url {
            Some(u) => {
                let u = u.trim_end_matches('/').to_string();
                match Url::parse(&u) {
                    Ok(p) if p.host_str().is_some() => u,
                    _ => {
                        return Err(Error::InvalidParams(
                            Msg::InvalidBaseUrl {
                                url: &format!("{u:?}"),
                            }
                            .text(self.lang),
                        ))
                    }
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
                    lang: self.lang,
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
    pub async fn new() -> Result<Client> {
        Self::builder().build().await
    }

    pub fn builder() -> ClientBuilder {
        ClientBuilder {
            http: None,
            base_url: None,
            consent_url: None,
            user_agent: None,
            retry: None,
            lang: Lang::default(),
            lazy: false,
            limiter: None,
            request_hook: None,
            sleeper: None,
        }
    }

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

    pub fn lang(&self) -> Lang {
        self.inner.cfg.lang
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

    pub(crate) async fn bootstrap(&self) -> Result<()> {
        let _ = self.do_get(&self.inner.cfg.consent_url).await;

        let url = format!("{}/v1/test/getcrumb", self.base_url());
        let body = self
            .do_get(&url)
            .await
            .map_err(|e| Error::context(Msg::CrumbFetch.text(self.lang()), e))?;
        let crumb = String::from_utf8_lossy(&body).trim().to_string();
        if crumb.is_empty() || crumb.contains("<html") {
            return Err(Error::Parse(
                Msg::CrumbInvalid {
                    crumb: &format!("{crumb:?}"),
                }
                .text(self.lang()),
            ));
        }
        *self.inner.crumb.write().unwrap_or_else(|e| e.into_inner()) = crumb;
        Ok(())
    }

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
