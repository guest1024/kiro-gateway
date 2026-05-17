use metrics_exporter_prometheus::{PrometheusBuilder, PrometheusHandle};
use std::sync::OnceLock;

static HANDLE: OnceLock<Option<PrometheusHandle>> = OnceLock::new();

pub const HTTP_REQUESTS_TOTAL: &str = "kiro_gateway_http_requests_total";
pub const HTTP_REQUEST_DURATION: &str = "kiro_gateway_http_request_duration_seconds";
pub const FIRST_TOKEN_LATENCY: &str = "kiro_gateway_first_token_latency_seconds";
pub const UPSTREAM_RETRIES_TOTAL: &str = "kiro_gateway_upstream_retries_total";
pub const UPSTREAM_REQUESTS_TOTAL: &str = "kiro_gateway_upstream_requests_total";
pub const TOKEN_REFRESH_TOTAL: &str = "kiro_gateway_token_refresh_total";
pub const PAYLOAD_TRIM_TOTAL: &str = "kiro_gateway_payload_trim_total";
pub const PAYLOAD_TRIM_DROPPED_ENTRIES: &str = "kiro_gateway_payload_trim_dropped_entries";

/// Install the Prometheus recorder once for the whole process.
///
/// Subsequent calls are no-ops. Returning `None` means metrics collection
/// is disabled (recorder install failed) — callers should treat metric
/// macros as best-effort and never panic on absence of a recorder.
pub fn init() -> Option<PrometheusHandle> {
    HANDLE
        .get_or_init(|| match PrometheusBuilder::new().install_recorder() {
            Ok(handle) => {
                describe_metrics();
                Some(handle)
            }
            Err(e) => {
                tracing::warn!(error = %e, "Failed to install Prometheus recorder");
                None
            }
        })
        .clone()
}

pub fn render() -> String {
    HANDLE
        .get()
        .and_then(|opt| opt.as_ref())
        .map(|h| h.render())
        .unwrap_or_else(|| "# metrics recorder not installed\n".to_string())
}

fn describe_metrics() {
    metrics::describe_counter!(
        HTTP_REQUESTS_TOTAL,
        "Number of HTTP requests served, labelled by route and status class"
    );
    metrics::describe_histogram!(
        HTTP_REQUEST_DURATION,
        metrics::Unit::Seconds,
        "Wall-clock duration of HTTP requests, labelled by route"
    );
    metrics::describe_histogram!(
        FIRST_TOKEN_LATENCY,
        metrics::Unit::Seconds,
        "Time from receiving a streaming request to first upstream byte, by route"
    );
    metrics::describe_counter!(
        UPSTREAM_RETRIES_TOTAL,
        "Number of upstream retries, labelled by reason (403/429/5xx/timeout)"
    );
    metrics::describe_counter!(
        UPSTREAM_REQUESTS_TOTAL,
        "Number of upstream calls, labelled by status class"
    );
    metrics::describe_counter!(
        TOKEN_REFRESH_TOTAL,
        "Number of token refresh attempts, labelled by outcome (success/failure)"
    );
    metrics::describe_counter!(
        PAYLOAD_TRIM_TOTAL,
        "Number of times the auto-trim path engaged, labelled by strategy (tokens|bytes)"
    );
    metrics::describe_counter!(
        PAYLOAD_TRIM_DROPPED_ENTRIES,
        "Total history entries dropped by auto-trim, labelled by strategy"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_init_is_idempotent() {
        let first = init();
        let second = init();
        assert_eq!(
            first.is_some(),
            second.is_some(),
            "init() must return the same shape on repeat calls"
        );
    }

    #[test]
    fn test_render_returns_string_in_either_state() {
        let _ = render();
    }

    #[test]
    fn test_metric_names_have_kiro_prefix() {
        for name in [
            HTTP_REQUESTS_TOTAL,
            HTTP_REQUEST_DURATION,
            FIRST_TOKEN_LATENCY,
            UPSTREAM_RETRIES_TOTAL,
            UPSTREAM_REQUESTS_TOTAL,
            TOKEN_REFRESH_TOTAL,
            PAYLOAD_TRIM_TOTAL,
            PAYLOAD_TRIM_DROPPED_ENTRIES,
        ] {
            assert!(
                name.starts_with("kiro_gateway_"),
                "metric '{}' missing project prefix",
                name
            );
        }
    }
}
