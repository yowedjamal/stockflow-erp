mod audit;
mod auth;
mod routes;
mod state;

use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use tower_http::cors::CorsLayer;
use tower_http::trace::TraceLayer;
use tracing_subscriber::EnvFilter;

use crate::state::AppState;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let db_url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "sqlite:best-erp.db?mode=rwc".to_string());
    let bind: SocketAddr = std::env::var("BIND_ADDR")
        .unwrap_or_else(|_| "0.0.0.0:8080".to_string())
        .parse()?;

    let opts: SqliteConnectOptions = db_url.parse()?;
    let pool = SqlitePoolOptions::new()
        .max_connections(8)
        .connect_with(opts.foreign_keys(true))
        .await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    auth::seed_first_admin(&pool).await?;

    let state = Arc::new(AppState { pool });
    let app = Router::new()
        .nest("/api", routes::router())
        .layer(CorsLayer::permissive()) // tighten once the client origin is fixed
        .layer(TraceLayer::new_for_http())
        .with_state(state);

    tracing::info!("best-erp server listening on {bind}");
    let listener = tokio::net::TcpListener::bind(bind).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
