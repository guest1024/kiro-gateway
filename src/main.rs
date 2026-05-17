mod account_errors;
mod account_manager;
mod auth;
mod config;
mod converters;
mod debug_logger;
mod debug_middleware;
mod error;
mod http;
mod kiro_errors;
mod mcp_tools;
mod metrics;
mod model_resolver;
mod models;
mod network_errors;
mod payload_guards;
mod routes;
mod streaming;
mod tokenizer;
mod truncation_state;
mod utils;

use axum::{
    extract::MatchedPath,
    middleware,
    response::IntoResponse,
    routing::{get, post},
    Router,
};
use std::sync::Arc;
use std::time::Instant;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

#[derive(Clone)]
pub struct AppState {
    pub auth_manager: Arc<auth::AuthManager>,
    pub http_client: Arc<http::KiroHttpClient>,
    pub model_resolver: Arc<model_resolver::ModelResolver>,
    pub debug_logger: Arc<debug_logger::DebugLogger>,
    pub profile_arn: Option<String>,
    pub truncation_cache: Arc<truncation_state::TruncationStateCache>,
    pub account_mgr: Option<Arc<account_manager::AccountManager>>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let log_level = std::env::var("LOG_LEVEL")
        .unwrap_or_else(|_| "INFO".to_string())
        .to_uppercase();

    let default_filter = match log_level.as_str() {
        "DEBUG" => "kiro_gateway=debug,tower_http=debug",
        "WARNING" | "WARN" => "kiro_gateway=warn",
        "ERROR" => "kiro_gateway=error",
        _ => "kiro_gateway=info",
    };

    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| default_filter.into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    let config = config::Config::load()?;

    let api_region = config
        .kiro_api_region
        .clone()
        .unwrap_or_else(|| config.kiro_region.clone());

    tracing::info!(
        host = %config.host,
        port = config.port,
        sso_region = %config.kiro_region,
        api_region = %api_region,
        "Starting Kiro Gateway"
    );

    let auth_manager = initialize_auth(&config).await?;
    let auth_manager = Arc::new(auth_manager);

    let http_client = http::KiroHttpClient::with_proxy(
        auth_manager.clone(),
        api_region.clone(),
        config.vpn_proxy_url.clone(),
    )?;

    let model_resolver = Arc::new(model_resolver::ModelResolver::with_profile_arn(
        auth_manager.clone(),
        api_region.clone(),
        config.profile_arn.clone(),
    ));

    model_resolver.clone().spawn_background_refresh();

    let debug_mode = debug_logger::DebugMode::from_env();
    if debug_mode.is_enabled() {
        tracing::info!(mode = ?debug_mode, "Debug logging enabled");
    }

    crate::utils::truncation::init_from_env();
    if crate::utils::truncation::is_enabled() {
        tracing::info!("Truncation recovery enabled");
    }

    let _metrics_handle = metrics::init();

    let debug_logger_arc = Arc::new(debug_logger::DebugLogger::new(debug_mode));

    let state = AppState {
        auth_manager,
        http_client: Arc::new(http_client),
        model_resolver,
        debug_logger: debug_logger_arc.clone(),
        profile_arn: config.profile_arn.clone(),
        truncation_cache: Arc::new(truncation_state::TruncationStateCache::new()),
        account_mgr: None,
    };

    let debug_logger_for_middleware = debug_logger_arc.clone();
    let api_routes = Router::new()
        .route("/v1/models", get(routes::openai::list_models))
        .route(
            "/v1/chat/completions",
            post(routes::openai::chat_completions),
        )
        .route("/v1/messages", post(routes::anthropic::messages))
        .route(
            "/v1/messages/count_tokens",
            post(routes::anthropic::count_tokens),
        )
        .layer(middleware::from_fn(auth::verify_api_key))
        .layer(middleware::from_fn_with_state(
            debug_logger_for_middleware,
            |axum::extract::State(logger): axum::extract::State<Arc<debug_logger::DebugLogger>>,
             req: axum::extract::Request,
             next: axum::middleware::Next| async move {
                debug_middleware::debug_logging_middleware_with_logger(logger, req, next).await
            },
        ));

    let app = Router::new()
        .route("/", get(routes::health::health_check))
        .route("/health", get(routes::health::health_check))
        .route("/metrics", get(metrics_endpoint))
        .merge(api_routes)
        .layer(middleware::from_fn(metrics_middleware))
        .layer(
            tower_http::cors::CorsLayer::new()
                .allow_origin(tower_http::cors::Any)
                .allow_methods([
                    axum::http::Method::GET,
                    axum::http::Method::POST,
                    axum::http::Method::OPTIONS,
                ])
                .allow_headers(tower_http::cors::Any),
        )
        .with_state(state);

    let addr = config.socket_addr()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;

    tracing::info!("Server listening on http://{}", addr);

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    tracing::info!("Server stopped cleanly");
    Ok(())
}

async fn metrics_endpoint() -> impl IntoResponse {
    (
        [(
            axum::http::header::CONTENT_TYPE,
            "text/plain; version=0.0.4",
        )],
        metrics::render(),
    )
}

async fn metrics_middleware(
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let route = req
        .extensions()
        .get::<MatchedPath>()
        .map(|p| p.as_str().to_string())
        .unwrap_or_else(|| "unknown".to_string());

    let started = Instant::now();
    let response = next.run(req).await;
    let elapsed = started.elapsed().as_secs_f64();
    let status = response.status().as_u16();
    let class = match status {
        100..=199 => "1xx",
        200..=299 => "2xx",
        300..=399 => "3xx",
        400..=499 => "4xx",
        500..=599 => "5xx",
        _ => "other",
    };

    ::metrics::counter!(
        crate::metrics::HTTP_REQUESTS_TOTAL,
        "route" => route.clone(),
        "status_class" => class,
    )
    .increment(1);
    ::metrics::histogram!(
        crate::metrics::HTTP_REQUEST_DURATION,
        "route" => route,
    )
    .record(elapsed);

    response
}

/// Wait for Ctrl-C (SIGINT) or SIGTERM, whichever fires first.
///
/// Returning from this future causes axum to stop accepting new connections
/// and wait for in-flight requests to complete before exiting.
async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(e) = tokio::signal::ctrl_c().await {
            tracing::error!(error = %e, "Failed to install Ctrl-C handler");
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                sig.recv().await;
            }
            Err(e) => {
                tracing::error!(error = %e, "Failed to install SIGTERM handler");
                std::future::pending::<()>().await;
            }
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => tracing::info!("Received Ctrl-C, shutting down"),
        _ = terminate => tracing::info!("Received SIGTERM, shutting down"),
    }
}

async fn initialize_auth(config: &config::Config) -> anyhow::Result<auth::AuthManager> {
    if let Some(ref db_file) = config.kiro_cli_db_file {
        tracing::info!("Loading credentials from kiro-cli SQLite: {:?}", db_file);
        return auth::AuthManager::load_from_sqlite_sync(
            db_file.clone(),
            config.kiro_region.clone(),
        )
        .map_err(|e| anyhow::anyhow!("Failed to load SQLite credentials: {}", e));
    }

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

    anyhow::bail!(
        "No authentication method configured. Set one of:\n\
        - KIRO_CLI_DB_FILE: path to kiro-cli SQLite database\n\
        - KIRO_CREDS_FILE: path to Kiro Desktop JSON credentials\n\
        - REFRESH_TOKEN: direct refresh token"
    );
}
