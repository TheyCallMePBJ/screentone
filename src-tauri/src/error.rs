use serde::Serialize;

/// Errors as the frontend sees them: `{ kind, message, url? }`.
#[derive(Debug, Serialize)]
pub struct AppError {
    /// `cloudflare`, `unsupported`, `timeout`, `extension`, `cancelled` or
    /// `other`.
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
        let message = e.to_string();
        match e {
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
                kind: "extension",
                message,
                url: None,
            },
            _ => Self::other(message),
        }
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
