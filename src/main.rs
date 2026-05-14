mod config;
mod error;
mod routes;
mod auth;
mod models;
mod converters;
mod http;
mod streaming;
mod model_resolver;
mod utils;

use axum::{routing::{get, post}, Router, middleware};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};
use std::sync::Arc;

#[derive(Clone)]
pub struct AppState {
    pub auth_manager: Arc<auth::AuthManager>,
    pub http_client: Arc<http::KiroHttpClient>,
    pub model_resolver: Arc<model_resolver::ModelResolver>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "kiro_gateway=debug,tower_http=debug".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    let config = config::Config::load()?;
    
    tracing::info!(
        host = %config.host,
        port = config.port,
        region = %config.kiro_region,
        "Starting Kiro Gateway"
    );

    let auth_manager = initialize_auth(&config).await?;
    let auth_manager = Arc::new(auth_manager);
    
    let http_client = http::KiroHttpClient::with_proxy(
        auth_manager.clone(),
        config.kiro_region.clone(),
        config.vpn_proxy_url.clone(),
    )?;
    
    let model_resolver = Arc::new(model_resolver::ModelResolver::new());
    
    let state = AppState {
        auth_manager,
        http_client: Arc::new(http_client),
        model_resolver,
    };

    let api_routes = Router::new()
        .route("/v1/models", get(routes::openai::list_models))
        .route("/v1/chat/completions", post(routes::openai::chat_completions))
        .route("/v1/messages", post(routes::anthropic::messages))
        .layer(middleware::from_fn(auth::verify_api_key));
    
    let app = Router::new()
        .route("/", get(routes::health::health_check))
        .route("/health", get(routes::health::health_check))
        .merge(api_routes)
        .with_state(state);

    let addr = config.socket_addr()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    
    tracing::info!("Server listening on http://{}", addr);
    
    axum::serve(listener, app).await?;

    Ok(())
}

async fn initialize_auth(config: &config::Config) -> anyhow::Result<auth::AuthManager> {
    if let Some(ref creds_file) = config.kiro_creds_file {
        tracing::info!("Loading credentials from file: {:?}", creds_file);
        return auth::AuthManager::load_from_file(creds_file.clone(), config.kiro_region.clone())
            .await
            .map_err(|e| anyhow::anyhow!("Failed to load credentials: {}", e));
    }
    
    if let Some(ref refresh_token) = config.refresh_token {
        tracing::info!("Using refresh token from environment");
        return Ok(auth::AuthManager::new(
            refresh_token.clone(),
            config.kiro_region.clone(),
            None,
            None,
            None,
        )?);
    }
    
    anyhow::bail!("No authentication method configured. Set KIRO_CREDS_FILE or REFRESH_TOKEN");
}
