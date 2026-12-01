//! OAuth logins for extension login buttons ([`FormRow::OAuth`]): the
//! authorize URL, recognising the redirect, and the token exchange. The host
//! shows the pages in a webview.
//!
//! Paperback's login buttons support the implicit flow (`token`, Anilist),
//! the authorization code flow (`code`), and the code flow with PKCE (`pkce`,
//! MyAnimeList). Extensions register `paperback://…` redirect URIs, which the
//! webview never loads: the host stops the navigation and reads it.
//!
//! [`FormRow::OAuth`]: crate::form::FormRow::OAuth

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};
use url::Url;

use crate::{
    Error, Result,
    form::OAuthRequest,
    net::{HttpRequest, HttpResponse},
};

/// RFC 7636 "unreserved" characters.
const VERIFIER_CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~";

/// A login in progress.
#[derive(Debug, Clone)]
pub struct Login {
    request: OAuthRequest,
    state: String,
    verifier: Option<String>,
    authorize_url: Url,
}

/// What the redirect gave.
#[derive(Debug, Clone, PartialEq)]
pub enum Redirect {
    /// Tokens for the extension's success handler: access, then refresh.
    Tokens(Vec<String>),
    /// Send this request, then read the tokens with [`Login::tokens`].
    Exchange(HttpRequest),
}

fn random_string(len: usize) -> Result<String> {
    let mut bytes = vec![0u8; len];
    getrandom::fill(&mut bytes).map_err(|e| Error::Login(format!("no randomness: {e}")))?;
    // 66 characters: the modulo bias is irrelevant here.
    Ok(bytes
        .iter()
        .map(|b| VERIFIER_CHARS[*b as usize % VERIFIER_CHARS.len()] as char)
        .collect())
}

/// Query and fragment parameters (implicit flows answer in the fragment).
fn params(url: &Url) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = url.query_pairs().into_owned().collect();
    if let Some(fragment) = url.fragment() {
        out.extend(url::form_urlencoded::parse(fragment.as_bytes()).into_owned());
    }
    out
}

fn param<'a>(params: &'a [(String, String)], name: &str) -> Option<&'a str> {
    params
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
        .filter(|v| !v.is_empty())
}

impl Login {
    pub fn start(request: OAuthRequest) -> Result<Self> {
        let mut url = Url::parse(&request.authorize_endpoint).map_err(|e| {
            Error::Login(format!(
                "bad authorize URL {:?}: {e}",
                request.authorize_endpoint
            ))
        })?;
        let kind = request.response_type.kind.as_str();
        let state = random_string(32)?;
        let verifier = match kind {
            "pkce" => {
                let len = request
                    .response_type
                    .pkce_code_length
                    .unwrap_or(64)
                    .clamp(43, 128);
                Some(random_string(len as usize)?)
            }
            "token" | "code" => None,
            other => {
                return Err(Error::Login(format!("unsupported login type {other:?}")));
            }
        };
        {
            let mut q = url.query_pairs_mut();
            q.append_pair("client_id", &request.client_id);
            q.append_pair(
                "response_type",
                if kind == "token" { "token" } else { "code" },
            );
            if let Some(redirect) = &request.redirect_uri {
                q.append_pair("redirect_uri", redirect);
            }
            if !request.scopes.is_empty() {
                q.append_pair("scope", &request.scopes.join(" "));
            }
            q.append_pair("state", &state);
            if let Some(verifier) = &verifier {
                if Self::s256(&request) {
                    q.append_pair(
                        "code_challenge",
                        &URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes())),
                    );
                    q.append_pair("code_challenge_method", "S256");
                } else {
                    q.append_pair("code_challenge", verifier);
                    q.append_pair("code_challenge_method", "plain");
                }
            }
        }
        Ok(Self {
            request,
            state,
            verifier,
            authorize_url: url,
        })
    }

    fn s256(request: &OAuthRequest) -> bool {
        request
            .response_type
            .pkce_code_method
            .as_deref()
            .is_some_and(|m| m.eq_ignore_ascii_case("s256"))
    }

    pub fn authorize_url(&self) -> &str {
        self.authorize_url.as_str()
    }

    /// Whether the webview going to `url` ends the login. The navigation
    /// should be stopped and `url` passed to [`Login::finish`].
    pub fn is_redirect(&self, url: &str) -> bool {
        let Ok(parsed) = Url::parse(url) else {
            return false;
        };
        if parsed.scheme() == "paperback" {
            return true;
        }
        if let Some(redirect) = &self.request.redirect_uri {
            return url.starts_with(redirect.as_str());
        }
        // No redirect URI given: the provider sends the client's registered
        // one. Recognise it by the answer it carries.
        let p = params(&parsed);
        let answered = ["access_token", "code", "error"]
            .iter()
            .any(|k| param(&p, k).is_some());
        answered && param(&p, "state").is_none_or(|s| s == self.state)
    }

    pub fn finish(&self, url: &str) -> Result<Redirect> {
        let url = Url::parse(url).map_err(|e| Error::Login(format!("bad redirect: {e}")))?;
        let p = params(&url);
        if let Some(error) = param(&p, "error") {
            let detail = param(&p, "error_description")
                .or(param(&p, "message"))
                .unwrap_or(error);
            return Err(Error::Login(detail.to_owned()));
        }
        if param(&p, "state").is_some_and(|s| s != self.state) {
            return Err(Error::Login(
                "the answer was for another login; try again".into(),
            ));
        }
        if self.request.response_type.kind == "token" {
            let access = param(&p, "access_token")
                .ok_or_else(|| Error::Login("no access token in the answer".into()))?;
            let mut tokens = vec![access.to_owned()];
            tokens.extend(param(&p, "refresh_token").map(str::to_owned));
            return Ok(Redirect::Tokens(tokens));
        }
        let code = param(&p, "code")
            .ok_or_else(|| Error::Login("no authorization code in the answer".into()))?;
        Ok(Redirect::Exchange(self.exchange(code)?))
    }

    fn exchange(&self, code: &str) -> Result<HttpRequest> {
        let rt = &self.request.response_type;
        let endpoint = rt
            .token_endpoint
            .clone()
            .ok_or_else(|| Error::Login("the extension gave no token endpoint".into()))?;
        let mut fields = vec![
            ("grant_type", "authorization_code".to_owned()),
            ("client_id", self.request.client_id.clone()),
            ("code", code.to_owned()),
        ];
        if let Some(redirect) = &self.request.redirect_uri {
            fields.push(("redirect_uri", redirect.clone()));
        }
        if let Some(verifier) = &self.verifier {
            fields.push(("code_verifier", verifier.clone()));
        }
        let (content_type, body) = if rt.form_encode_grant {
            let mut form = url::form_urlencoded::Serializer::new(String::new());
            for (k, v) in &fields {
                form.append_pair(k, v);
            }
            ("application/x-www-form-urlencoded", form.finish())
        } else {
            let map: serde_json::Map<String, serde_json::Value> = fields
                .into_iter()
                .map(|(k, v)| (k.to_owned(), v.into()))
                .collect();
            (
                "application/json",
                serde_json::Value::Object(map).to_string(),
            )
        };
        Ok(HttpRequest {
            method: "POST".into(),
            url: endpoint,
            headers: vec![
                ("content-type".into(), content_type.into()),
                ("accept".into(), "application/json".into()),
            ],
            body: Some(body.into_bytes()),
        })
    }

    /// Reads the token endpoint's answer.
    pub fn tokens(response: &HttpResponse) -> Result<Vec<String>> {
        let body: serde_json::Value = serde_json::from_slice(&response.body).unwrap_or_default();
        let text = |k: &str| {
            body.get(k)
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
        };
        if !(200..300).contains(&response.status) {
            let detail = text("error_description")
                .or(text("message"))
                .or(text("error"))
                .map_or_else(|| format!("HTTP {}", response.status), str::to_owned);
            return Err(Error::Login(detail));
        }
        let access = text("access_token")
            .ok_or_else(|| Error::Login("the token answer has no access token".into()))?;
        let mut tokens = vec![access.to_owned()];
        tokens.extend(text("refresh_token").map(str::to_owned));
        Ok(tokens)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::form::OAuthResponseType;

    fn request(kind: &str, redirect: Option<&str>) -> OAuthRequest {
        OAuthRequest {
            authorize_endpoint: "https://auth.test/oauth/authorize?lang=en".into(),
            client_id: "client 1".into(),
            redirect_uri: redirect.map(Into::into),
            scopes: vec!["read".into(), "write".into()],
            response_type: OAuthResponseType {
                kind: kind.into(),
                token_endpoint: Some("https://auth.test/oauth/token".into()),
                pkce_code_length: Some(64),
                pkce_code_method: Some("plain".into()),
                form_encode_grant: true,
            },
        }
    }

    fn query(login: &Login) -> Vec<(String, String)> {
        params(&Url::parse(login.authorize_url()).unwrap())
    }

    #[test]
    fn pkce_plain_like_myanimelist() {
        let login = Login::start(request("pkce", Some("paperback://malAuth"))).unwrap();
        let q = query(&login);
        assert_eq!(param(&q, "lang"), Some("en"));
        assert_eq!(param(&q, "client_id"), Some("client 1"));
        assert_eq!(param(&q, "response_type"), Some("code"));
        assert_eq!(param(&q, "redirect_uri"), Some("paperback://malAuth"));
        assert_eq!(param(&q, "scope"), Some("read write"));
        assert_eq!(param(&q, "code_challenge_method"), Some("plain"));
        let verifier = login.verifier.clone().unwrap();
        assert_eq!(verifier.len(), 64);
        assert!(verifier.bytes().all(|b| VERIFIER_CHARS.contains(&b)));
        assert_eq!(param(&q, "code_challenge"), Some(verifier.as_str()));

        // The provider's own pages aren't the redirect.
        assert!(!login.is_redirect(login.authorize_url()));
        assert!(!login.is_redirect("https://auth.test/login?code=x"));
        let back = format!("paperback://malAuth?code=abc&state={}", login.state);
        assert!(login.is_redirect(&back));
        let Redirect::Exchange(req) = login.finish(&back).unwrap() else {
            panic!("expected a token exchange");
        };
        assert_eq!(req.url, "https://auth.test/oauth/token");
        assert_eq!(
            req.header("content-type"),
            Some("application/x-www-form-urlencoded")
        );
        let body = String::from_utf8(req.body.unwrap()).unwrap();
        let form: Vec<(String, String)> = url::form_urlencoded::parse(body.as_bytes())
            .into_owned()
            .collect();
        assert_eq!(param(&form, "grant_type"), Some("authorization_code"));
        assert_eq!(param(&form, "code"), Some("abc"));
        assert_eq!(param(&form, "code_verifier"), Some(verifier.as_str()));
        assert_eq!(param(&form, "redirect_uri"), Some("paperback://malAuth"));

        // Another login's answer is refused.
        assert!(
            login
                .finish("paperback://malAuth?code=abc&state=other")
                .is_err()
        );
    }

    #[test]
    fn pkce_s256_and_json_grant() {
        let mut r = request("pkce", Some("https://app.test/callback"));
        r.response_type.pkce_code_method = Some("S256".into());
        r.response_type.form_encode_grant = false;
        let login = Login::start(r).unwrap();
        let q = query(&login);
        let verifier = login.verifier.clone().unwrap();
        assert_eq!(param(&q, "code_challenge_method"), Some("S256"));
        assert_eq!(
            param(&q, "code_challenge").unwrap(),
            URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
        );
        assert!(login.is_redirect("https://app.test/callback?code=1"));
        let Redirect::Exchange(req) = login.finish("https://app.test/callback?code=1").unwrap()
        else {
            panic!("expected a token exchange");
        };
        let body: serde_json::Value = serde_json::from_slice(&req.body.unwrap()).unwrap();
        assert_eq!(body["code_verifier"], verifier.as_str());
        assert_eq!(body["client_id"], "client 1");
    }

    #[test]
    fn implicit_flow_like_anilist() {
        let mut r = request("token", None);
        r.scopes.clear();
        let login = Login::start(r).unwrap();
        let q = query(&login);
        assert_eq!(param(&q, "response_type"), Some("token"));
        assert_eq!(param(&q, "redirect_uri"), None);
        assert_eq!(param(&q, "scope"), None);
        assert!(!login.is_redirect(login.authorize_url()));
        // Anilist answers on its registered redirect, in the fragment, without state.
        let back = "https://anilist.co/api/v2/oauth/pin#access_token=tok&token_type=Bearer&expires_in=31536000";
        assert!(login.is_redirect(back));
        assert_eq!(
            login.finish(back).unwrap(),
            Redirect::Tokens(vec!["tok".into()])
        );
        assert!(login.is_redirect("paperback://anilist#access_token=tok"));
    }

    #[test]
    fn errors_are_reported() {
        let login = Login::start(request("code", Some("paperback://x"))).unwrap();
        let err = login
            .finish("paperback://x?error=access_denied&error_description=The+user+said+no")
            .unwrap_err();
        assert_eq!(err.to_string(), "login failed: The user said no");
        assert!(Login::start(request("magic", None)).is_err());

        let ok = HttpResponse {
            status: 200,
            headers: vec![],
            body: br#"{"access_token":"a","refresh_token":"r","expires_in":3600}"#.to_vec(),
            url: String::new(),
        };
        assert_eq!(Login::tokens(&ok).unwrap(), ["a", "r"]);
        let bad = HttpResponse {
            status: 400,
            body: br#"{"error":"invalid_grant","message":"code expired"}"#.to_vec(),
            ..ok
        };
        assert_eq!(
            Login::tokens(&bad).unwrap_err().to_string(),
            "login failed: code expired"
        );
    }
}
