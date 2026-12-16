use axum::{
    extract::{Form, Request, State},
    http::{header, StatusCode},
    middleware::Next,
    response::{Html, IntoResponse, Response},
};
use serde::Deserialize;
use std::sync::Arc;
pub struct Access {
    pub token: Option<String>,
    pub sessions: std::sync::Mutex<std::collections::HashMap<String, std::time::Instant>>,
    pub secure_cookie: bool,
}
pub fn validate_binding(bind: &str, token: Option<&str>) -> anyhow::Result<()> {
    let addr: std::net::SocketAddr = bind.parse()?;
    if token.is_some_and(|t| t.len() < 32) {
        anyhow::bail!("SGPX_ACCESS_TOKEN deve ter pelo menos 32 caracteres.");
    }
    if !addr.ip().is_loopback() && token.is_none() {
        anyhow::bail!("Acesso pela rede exige SGPX_ACCESS_TOKEN de pelo menos 32 caracteres e HTTPS no proxy.");
    }
    Ok(())
}
fn same_secret(a: &str, b: &str) -> bool {
    let mut diff = a.len() ^ b.len();
    for (x, y) in a.bytes().zip(b.bytes()) {
        diff |= (x ^ y) as usize;
    }
    diff == 0
}
pub fn authorized(access: &Access, headers: &axum::http::HeaderMap) -> bool {
    let Some(token) = access.token.as_deref() else {
        return true;
    };
    let bearer = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    if bearer.is_some_and(|b| same_secret(b, token)) {
        return true;
    }
    headers
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|c| {
            c.split(';').any(|p| {
                p.trim().strip_prefix("sgpx_session=").is_some_and(|v| {
                    access
                        .sessions
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .get(v)
                        .is_some_and(|expires| *expires > std::time::Instant::now())
                })
            })
        })
}
pub async fn protect(State(access): State<Arc<Access>>, request: Request, next: Next) -> Response {
    if request.uri().path() == "/login" || authorized(&access, request.headers()) {
        return next.run(request).await;
    }
    if request.uri().path().starts_with("/api/") {
        return (
            StatusCode::UNAUTHORIZED,
            axum::Json(serde_json::json!({"error":"Autenticação necessária."})),
        )
            .into_response();
    }
    axum::response::Redirect::to("/login").into_response()
}
pub async fn login_page() -> Html<&'static str> {
    Html(
        r#"<!doctype html><html lang="pt-BR"><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>Acesso SGP-X</title><body><main><h1>Acesso ao SGP-X</h1><form method="post" action="/login"><label>Chave de acesso <input name="token" type="password" autocomplete="current-password" required maxlength="512"></label><button>Entrar</button></form></main></body></html>"#,
    )
}
#[derive(Deserialize)]
pub struct Login {
    token: String,
}
pub async fn login(State(access): State<Arc<Access>>, Form(input): Form<Login>) -> Response {
    static LAST_ATTEMPT: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    {
        let mut last = LAST_ATTEMPT.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(250)) {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                "Aguarde antes de tentar novamente.",
            )
                .into_response();
        }
        *last = Some(std::time::Instant::now());
    }
    if !access
        .token
        .as_deref()
        .is_some_and(|t| same_secret(t, &input.token))
    {
        return (StatusCode::UNAUTHORIZED, "Chave de acesso inválida.").into_response();
    }
    let session = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    {
        let mut sessions = access.sessions.lock().unwrap_or_else(|e| e.into_inner());
        sessions.retain(|_, expires| *expires > std::time::Instant::now());
        if sessions.len() >= 100 {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                "Limite de sessões ativas atingido.",
            )
                .into_response();
        }
        sessions.insert(
            session.clone(),
            std::time::Instant::now() + std::time::Duration::from_secs(28800),
        );
    }
    let secure = if access.secure_cookie { "; Secure" } else { "" };
    (
        [
            (
                header::SET_COOKIE,
                format!(
                    "sgpx_session={}; HttpOnly; SameSite=Strict; Path=/; Max-Age=28800{}",
                    session, secure
                ),
            ),
            (header::LOCATION, "/".into()),
        ],
        StatusCode::SEE_OTHER,
    )
        .into_response()
}
