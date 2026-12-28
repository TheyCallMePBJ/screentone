//! Extension-defined forms (source settings, login, tracker progress), as
//! snapshots the UI can render.
//!
//! The form itself (with its callbacks) stays inside the extension; a
//! [`Form`] is one rendering of it, identified by `handle`. Act on it with
//! [`FormAction`]s, which return the form rendered again.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Form {
    pub handle: u64,
    /// The form has a submit action (tracker progress forms do; settings
    /// apply as they change).
    pub submittable: bool,
    pub sections: Vec<FormSection>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FormSection {
    pub id: String,
    pub header: Option<String>,
    pub footer: Option<String>,
    pub rows: Vec<FormRow>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SelectOption {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FormRow {
    Label {
        id: String,
        label: String,
        value: Option<String>,
        #[serde(default)]
        subtitle: Option<String>,
        /// Tapping it does something ([`FormAction::Tap`]); 0.9 builds
        /// pick lists out of these, with a check mark as the value.
        #[serde(default)]
        selectable: bool,
    },
    MultilineLabel {
        id: String,
        label: String,
        value: Option<String>,
    },
    /// `value` is the URL to open.
    Link {
        id: String,
        label: String,
        value: Option<String>,
    },
    Header {
        id: String,
        title: String,
        subtitle: Option<String>,
        image_url: Option<String>,
    },
    Button {
        id: String,
        label: String,
    },
    /// Opens another form ([`FormAction::Open`]).
    NavigationButton {
        id: String,
        label: String,
        /// A summary of what the form holds ("3 items").
        #[serde(default)]
        value: Option<String>,
        #[serde(default)]
        subtitle: Option<String>,
    },
    Select {
        id: String,
        label: String,
        options: Vec<SelectOption>,
        multi: bool,
        /// Selected option values.
        value: Vec<String>,
    },
    Stepper {
        id: String,
        label: String,
        #[serde(default)]
        subtitle: Option<String>,
        value: f64,
        min: Option<f64>,
        max: Option<f64>,
        step: Option<f64>,
    },
    Switch {
        id: String,
        label: String,
        #[serde(default)]
        subtitle: Option<String>,
        value: bool,
    },
    Input {
        id: String,
        label: String,
        /// A password field.
        secure: bool,
        value: String,
    },
    /// A login button. The host runs the flow and reports the tokens with
    /// [`FormAction::OAuthSuccess`].
    #[serde(rename = "oauth")]
    OAuth {
        id: String,
        label: String,
        #[serde(default)]
        subtitle: Option<String>,
        oauth: OAuthRequest,
    },
    /// A row type this version doesn't know.
    Unknown {
        id: String,
        label: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OAuthRequest {
    pub authorize_endpoint: String,
    pub client_id: String,
    pub redirect_uri: Option<String>,
    pub scopes: Vec<String>,
    pub response_type: OAuthResponseType,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OAuthResponseType {
    /// `token` (implicit flow), `code`, or `pkce`.
    #[serde(rename = "type")]
    pub kind: String,
    pub token_endpoint: Option<String>,
    pub pkce_code_length: Option<u32>,
    /// `S256` or `plain`.
    pub pkce_code_method: Option<String>,
    /// Send the token request form-encoded rather than as JSON.
    pub form_encode_grant: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FormAction {
    /// Render again. `reload` also asks the extension for its sections again
    /// (and drops unsaved edits).
    Render {
        #[serde(default)]
        reload: bool,
    },
    Set {
        row: String,
        value: serde_json::Value,
    },
    Tap {
        row: String,
    },
    /// Opens a navigation button's form; returns the new form.
    Open {
        row: String,
    },
    /// A login finished: the access token, then the refresh token if any.
    #[serde(rename = "oauth_success")]
    OAuthSuccess {
        row: String,
        tokens: Vec<String>,
    },
    /// Submits the values of every input row. Returns no form.
    Submit,
    /// Forgets the form. Returns no form.
    Close,
}
