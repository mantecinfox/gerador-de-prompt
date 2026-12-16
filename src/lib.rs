pub mod audit;
pub mod auth;
pub mod config;
pub mod db;
pub mod error;
pub mod export;
pub mod http;
pub mod llm;
pub mod parse;
pub mod pipeline;
pub mod prompts;
pub mod rules;
pub mod sectors;
pub mod state;

use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

pub async fn run() -> anyhow::Result<()> {
    let _ = dotenvy::dotenv();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "sgpx=info,tower_http=info".into()),
        )
        .init();

    let config = config::Config::from_env()?;
    auth::validate_binding(&config.bind, config.access_token.as_deref())?;
    let pool = db::connect(&config).await?;
    db::prepare(&pool, &config).await?;

    let http_client = reqwest::Client::builder().user_agent("sgpx/0.1").build()?;
    let state = state::AppState {
        pool,
        http: http_client,
        jobs: Arc::new(Mutex::new(HashSet::new())),
    };
    let access = Arc::new(auth::Access {
        token: config.access_token,
        sessions: std::sync::Mutex::new(std::collections::HashMap::new()),
        secure_cookie: std::env::var("SGPX_COOKIE_SECURE").map_or(
            !config.bind.parse::<SocketAddr>()?.ip().is_loopback(),
            |v| v != "false",
        ),
    });
    let login = axum::Router::new()
        .route(
            "/login",
            axum::routing::get(auth::login_page).post(auth::login),
        )
        .with_state(access.clone());
    let app = http::router(state)
        .merge(login)
        .layer(axum::middleware::from_fn_with_state(access, auth::protect));
    let addr: SocketAddr = config.bind.parse()?;
    tracing::info!(%addr, "SGP-X no ar");
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

#[cfg(test)]
extern crate self as sgpx;
#[cfg(test)]
#[path = "../tests/high_complexity.rs"]
mod high_complexity;
