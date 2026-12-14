use std::time::Duration;

/// Errors surfaced by the core crate.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The extension threw (or rejected) with this message. Messages are meant
    /// for users and are shown as-is.
    #[error("{message}")]
    Extension {
        message: String,
        stack: Option<String>,
    },

    /// A Cloudflare challenge blocked a request made during the call. The UI
    /// should offer the bypass flow (see `Source::cloudflare_bypass_request`).
    #[error("Cloudflare challenge on {url}")]
    Cloudflare { url: String, message: String },

    /// The call didn't finish in time.
    #[error("{what} timed out after {after:?}")]
    Timeout { what: String, after: Duration },

    /// The bundle failed to load or doesn't look like a Paperback 0.8 source.
    #[error("failed to load extension: {0}")]
    Load(String),

    /// The extension doesn't implement the requested capability.
    #[error("{source_id} does not support {capability}")]
    Unsupported {
        source_id: String,
        capability: &'static str,
    },

    /// The JS engine itself failed (out of memory, interrupted, internal error).
    #[error("JavaScript engine error: {0}")]
    Engine(String),

    /// The extension returned data that doesn't match the expected shape.
    #[error("unexpected data from {method}: {detail}")]
    Protocol { method: String, detail: String },

    #[error(transparent)]
    Http(#[from] crate::net::HttpError),

    #[error(transparent)]
    Io(#[from] std::io::Error),

    #[error(transparent)]
    Json(#[from] serde_json::Error),

    #[error("library database: {0}")]
    Database(#[from] rusqlite::Error),

    /// An OAuth login didn't finish (the provider refused, or the token
    /// exchange failed).
    #[error("login failed: {0}")]
    Login(String),

    /// A request the library can't do as asked (an empty or taken name, …);
    /// the message says why.
    #[error("{0}")]
    Invalid(String),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

impl From<rquickjs::Error> for Error {
    fn from(e: rquickjs::Error) -> Self {
        Error::Engine(e.to_string())
    }
}
