//! Thin API client for the gpui app. All server traffic goes through here —
//! no business logic in the UI layer.
//!
//! reqwest needs tokio's reactor, but gpui drives `cx.spawn` futures on its
//! own executor. Bridge: spawn HTTP work on a dedicated tokio runtime and
//! await the result through a oneshot channel (a Receiver polls fine on any
//! executor — no reactor required on the gpui side).

use std::sync::OnceLock;

use best_domain::{LoginRequest, Session};
use serde::Deserialize;
use serde_json::Value;

const BASE: &str = "http://127.0.0.1:8080/api";

fn rt() -> &'static tokio::runtime::Runtime {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("tokio runtime")
    })
}

async fn bridge<F, T>(f: F) -> anyhow::Result<T>
where
    F: std::future::Future<Output = anyhow::Result<T>> + Send + 'static,
    T: Send + 'static,
{
    let (tx, rx) = tokio::sync::oneshot::channel();
    rt().spawn(async move {
        let _ = tx.send(f.await);
    });
    rx.await.map_err(|_| anyhow::anyhow!("api task dropped"))?
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModuleInfo {
    pub id: String,
    pub label: String,
}

pub async fn fetch_modules() -> anyhow::Result<Vec<ModuleInfo>> {
    bridge(async {
        let mods = reqwest::get(format!("{BASE}/modules"))
            .await?
            .json::<Vec<ModuleInfo>>()
            .await?;
        Ok(mods)
    })
    .await
}

pub async fn login(login: String, password: String) -> anyhow::Result<Session> {
    bridge(async move {
        let resp = reqwest::Client::new()
            .post(format!("{BASE}/auth/login"))
            .json(&LoginRequest { login, password })
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("identifiants invalides");
        }
        Ok(resp.json::<Session>().await?)
    })
    .await
}

/// Authenticated client — holds the session token.
#[derive(Clone)]
pub struct Client {
    token: String,
    http: reqwest::Client,
}

impl Client {
    pub fn new(token: String) -> Self {
        Client {
            token,
            http: reqwest::Client::new(),
        }
    }

    pub async fn get(&self, path: &str) -> anyhow::Result<Value> {
        let c = self.clone();
        let path = path.to_string();
        bridge(async move {
            let resp = c
                .http
                .get(format!("{BASE}{path}"))
                .bearer_auth(&c.token)
                .send()
                .await?;
            let status = resp.status();
            if !status.is_success() {
                let body = resp.text().await.unwrap_or_default();
                anyhow::bail!("{}: {}", status, body);
            }
            Ok(resp.json::<Value>().await?)
        })
        .await
    }

    /// Raw body (e.g. the auto-declaration HTML download).
    pub async fn get_raw(&self, path: &str) -> anyhow::Result<String> {
        let c = self.clone();
        let path = path.to_string();
        bridge(async move {
            let resp = c
                .http
                .get(format!("{BASE}{path}"))
                .bearer_auth(&c.token)
                .send()
                .await?;
            let status = resp.status();
            if !status.is_success() {
                let body = resp.text().await.unwrap_or_default();
                anyhow::bail!("{}: {}", status, body);
            }
            Ok(resp.text().await?)
        })
        .await
    }

    /// JSON body or null — for PUT endpoints.
    pub async fn put(&self, path: &str, body: Value) -> anyhow::Result<Value> {
        let c = self.clone();
        let path = path.to_string();
        bridge(async move {
            let resp = c
                .http
                .put(format!("{BASE}{path}"))
                .bearer_auth(&c.token)
                .json(&body)
                .send()
                .await?;
            let status = resp.status();
            if !status.is_success() {
                let body = resp.text().await.unwrap_or_default();
                anyhow::bail!("{}: {}", status, body);
            }
            if status == reqwest::StatusCode::NO_CONTENT {
                return Ok(Value::Null);
            }
            Ok(resp.json::<Value>().await?)
        })
        .await
    }

    /// DELETE — endpoints return 204 No Content on success.
    #[allow(dead_code)] // wired by list CRUD actions
    pub async fn del(&self, path: &str) -> anyhow::Result<Value> {
        let c = self.clone();
        let path = path.to_string();
        bridge(async move {
            let resp = c
                .http
                .delete(format!("{BASE}{path}"))
                .bearer_auth(&c.token)
                .send()
                .await?;
            let status = resp.status();
            if !status.is_success() {
                let body = resp.text().await.unwrap_or_default();
                anyhow::bail!("{}: {}", status, body);
            }
            Ok(Value::Null)
        })
        .await
    }

    pub async fn post(&self, path: &str, body: Value) -> anyhow::Result<Value> {
        let c = self.clone();
        let path = path.to_string();
        bridge(async move {
            let resp = c
                .http
                .post(format!("{BASE}{path}"))
                .bearer_auth(&c.token)
                .json(&body)
                .send()
                .await?;
            let status = resp.status();
            if !status.is_success() {
                let body = resp.text().await.unwrap_or_default();
                anyhow::bail!("{}: {}", status, body);
            }
            if status == reqwest::StatusCode::NO_CONTENT {
                return Ok(Value::Null);
            }
            Ok(resp.json::<Value>().await?)
        })
        .await
    }
}
