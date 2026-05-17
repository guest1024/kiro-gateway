use crate::error::Error;

#[allow(dead_code)]
pub fn classify_network_error(err: &reqwest::Error) -> Error {
    let msg = err.to_string();
    let lower = msg.to_lowercase();

    if err.is_timeout() {
        if lower.contains("connect") {
            return Error::Network(
                "Connection timeout - could not reach Kiro API within the time limit. \
                Check your network connection or VPN_PROXY_URL setting."
                    .to_string(),
            );
        }
        return Error::Network(
            "Response timeout - Kiro API did not respond in time. \
            This may be a temporary server issue. Retrying..."
                .to_string(),
        );
    }

    if err.is_connect() {
        if lower.contains("dns") || lower.contains("resolve") || lower.contains("no such host") {
            return Error::Network(
                "DNS resolution failed - cannot resolve Kiro API hostname. \
                Check your internet connection. If using VPN, ensure DNS is routed through it."
                    .to_string(),
            );
        }
        if lower.contains("refused") {
            return Error::Network(
                "Connection refused - Kiro API is not accepting connections. \
                This may be a temporary outage. Try again in a few moments."
                    .to_string(),
            );
        }
        if lower.contains("reset") {
            return Error::Network(
                "Connection reset - the connection was interrupted. \
                This may be caused by a firewall or proxy. Check VPN_PROXY_URL if configured."
                    .to_string(),
            );
        }
        if lower.contains("proxy") {
            return Error::Network(
                "Proxy connection failed - cannot connect through the configured proxy. \
                Check VPN_PROXY_URL setting and ensure the proxy is accessible."
                    .to_string(),
            );
        }
        if lower.contains("ssl") || lower.contains("tls") || lower.contains("certificate") {
            return Error::Network(
                "SSL/TLS error - certificate verification failed. \
                This may indicate a MITM proxy or expired certificate."
                    .to_string(),
            );
        }
        return Error::Network(format!(
            "Connection failed - could not connect to Kiro API. \
            Check your network connection. Technical details: {}",
            err
        ));
    }

    if lower.contains("too many redirects") {
        return Error::Network(
            "Too many redirects - the server is redirecting in a loop. \
            This is likely a server-side configuration issue."
                .to_string(),
        );
    }

    Error::Network(format!(
        "Network request failed: {}. \
        Check your internet connection and try again.",
        err
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_error_module_exists() {
        let err = Error::Network("test".to_string());
        assert!(err.to_string().contains("test"));
    }
}
