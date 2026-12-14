use serde::Serialize;

/// Errors as the frontend sees them: `{ kind, message, url? }`.
#[derive(Debug, Serialize)]
pub struct AppError {
    /// `cloudflare`, `unsupported`, `timeout` (a call or request took too
    /// long), `network` (the site couldn't be reached), `extension` (the
    /// source threw), `limit` (the source ran out of memory or ran too long
    /// without answering), `cancelled` or `other`.
    pub kind: &'static str,
    pub message: String,
    /// For `cloudflare`: the URL that was challenged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

impl AppError {
    pub fn other(message: impl Into<String>) -> Self {
        Self {
            kind: "other",
            message: message.into(),
            url: None,
        }
    }
}

impl From<screentone_core::Error> for AppError {
    fn from(e: screentone_core::Error) -> Self {
        use screentone_core::Error as E;
        use screentone_core::net::HttpError;
        let message = e.to_string();
        // Every failure reaching the UI goes in the log, for bug reports.
        tracing::warn!(error = %message, "command failed");
        match e {
            E::Http(HttpError::Timeout { .. }) => Self {
                kind: "timeout",
                message,
                url: None,
            },
            E::Http(HttpError::Network { .. }) => Self {
                kind: "network",
                message,
                url: None,
            },
            E::Engine(_) => Self {
                kind: "limit",
                message,
                url: None,
            },
            E::Cloudflare { url, .. } => Self {
                kind: "cloudflare",
                message,
                url: Some(url),
            },
            E::Unsupported { .. } => Self {
                kind: "unsupported",
                message,
                url: None,
            },
            E::Timeout { .. } => Self {
                kind: "timeout",
                message,
                url: None,
            },
            E::Extension { .. } => Self {
                kind: extension_kind(&message),
                message,
                url: None,
            },
            _ => Self::other(message),
        }
    }
}

/// A source's error that passes on a failed request keeps the wording the
/// host gave it (`runtime::natives::describe_http_error`); those count as the
/// request's failure rather than the source's.
fn extension_kind(message: &str) -> &'static str {
    if message.contains("The request to ") && message.contains(" timed out") {
        "timeout"
    } else if message.contains("request to ") && message.contains(" failed: ") {
        "network"
    } else {
        "extension"
    }
}

impl From<tauri::Error> for AppError {
    fn from(e: tauri::Error) -> Self {
        Self::other(e.to_string())
    }
}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        Self::other(e.to_string())
    }
}

pub type AppResult<T> = Result<T, AppError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_requests_passed_on_by_a_source_keep_their_kind() {
        assert_eq!(
            extension_kind("Error: The request to https://a.test/x timed out"),
            "timeout"
        );
        assert_eq!(
            extension_kind("request to https://a.test/x failed: error sending request: dns error"),
            "network"
        );
        assert_eq!(
            extension_kind("Cannot read properties of undefined"),
            "extension"
        );
    }
}
