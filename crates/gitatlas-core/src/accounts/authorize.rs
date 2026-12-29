//! Sending a public key to the account of the user, with a permission they give in the browser
//! (OAuth's device flow). The permission is used once and is not kept.

use std::{fmt, time::Duration};

use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};

use super::{AccountError, Site, computer::computer_name};

/// The applications registered for GitAtlas in each site. They are public: this way of entering has
/// no secret. Without one, the user pastes the key.
const GITHUB: Option<&str> = option_env!("GITATLAS_GITHUB_CLIENT_ID");
const GITLAB: Option<&str> = option_env!("GITATLAS_GITLAB_CLIENT_ID");

const GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";
/// More than any answer.
const MOST_BYTES: u64 = 256 * 1024;

/// Where to ask for the permission.
#[derive(Debug, Clone)]
pub struct Authorizer {
    client_id: String,
    device: String,
    token: String,
    keys: String,
    /// The least that lets a key in.
    scope: &'static str,
    agent: ureq::Agent,
}

/// What the user types in the browser.
#[derive(Clone, Deserialize)]
pub struct DeviceCode {
    device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    /// With the code already typed. Not all the sites have it.
    verification_uri_complete: Option<String>,
    /// Seconds until it is no longer accepted.
    pub expires_in: u64,
    /// Seconds between one question and the next.
    #[serde(default = "five")]
    pub interval: u64,
}

fn five() -> u64 {
    5
}

impl DeviceCode {
    pub fn page(&self) -> &str {
        self.verification_uri_complete.as_deref().unwrap_or(&self.verification_uri)
    }
}

impl fmt::Debug for DeviceCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeviceCode").field("user_code", &self.user_code).finish_non_exhaustive()
    }
}

/// The permission to send a key.
pub struct Token(String);

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token")
    }
}

/// The answer to "did they type it yet?".
#[derive(Debug)]
pub enum Polled {
    /// With how many seconds to wait, at least, before asking again.
    Waiting(u64),
    Allowed(Token),
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Answer {
    access_token: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
    interval: Option<u64>,
}

impl Authorizer {
    /// `None` when the user has to paste the key.
    pub fn of(site: Site) -> Option<Self> {
        match site {
            Site::GitHub => {
                Some(Self::github(GITHUB?, "https://github.com", "https://api.github.com"))
            }
            Site::GitLab => Some(Self::gitlab(GITLAB?, "https://gitlab.com")),
            // It has no such way of entering.
            Site::Bitbucket => None,
        }
    }

    pub fn github(client_id: &str, web: &str, api: &str) -> Self {
        Self {
            client_id: client_id.to_owned(),
            device: format!("{web}/login/device/code"),
            token: format!("{web}/login/oauth/access_token"),
            keys: format!("{api}/user/keys"),
            scope: "write:public_key",
            agent: agent(),
        }
    }

    pub fn gitlab(client_id: &str, web: &str) -> Self {
        Self {
            client_id: client_id.to_owned(),
            device: format!("{web}/oauth/authorize_device"),
            token: format!("{web}/oauth/token"),
            keys: format!("{web}/api/v4/user/keys"),
            // There is none only for keys.
            scope: "api",
            agent: agent(),
        }
    }

    pub fn start(&self) -> Result<DeviceCode, AccountError> {
        let body = json!({ "client_id": self.client_id, "scope": self.scope });
        let (status, text) = self.post(&self.device, None, &body)?;
        parsed(&text).ok_or_else(|| refused(status, &text))
    }

    pub fn poll(&self, code: &DeviceCode) -> Result<Polled, AccountError> {
        let body = json!({
            "client_id": self.client_id,
            "device_code": code.device_code,
            "grant_type": GRANT,
        });
        let (status, text) = self.post(&self.token, None, &body)?;
        let answer: Answer = parsed(&text).unwrap_or_default();
        if let Some(token) = answer.access_token {
            return Ok(Polled::Allowed(Token(token)));
        }
        match answer.error.as_deref() {
            Some("authorization_pending") => Ok(Polled::Waiting(code.interval)),
            Some("slow_down") => Ok(Polled::Waiting(answer.interval.unwrap_or(code.interval + 5))),
            Some("expired_token") => Err(AccountError::CodeExpired),
            Some("access_denied") => Err(AccountError::Denied),
            _ => Err(refused(status, &text)),
        }
    }

    pub fn send_key(&self, token: &Token, public: &str) -> Result<(), AccountError> {
        let title = format!("GitAtlas em {}", computer_name());
        let body = json!({ "title": title, "key": public });
        let (status, text) = self.post(&self.keys, Some(token), &body)?;
        // The user chose a key that the account already has.
        let is_there = matches!(status, 400 | 422)
            && ["already in use", "already been taken"].iter().any(|it| text.contains(it));
        if status == 201 || is_there { Ok(()) } else { Err(refused(status, &text)) }
    }

    fn post(
        &self,
        address: &str,
        token: Option<&Token>,
        body: &Value,
    ) -> Result<(u16, String), AccountError> {
        let mut request = self.agent.post(address);
        request = request.header("Accept", "application/json");
        request = request.header("Content-Type", "application/json");
        if let Some(Token(token)) = token {
            request = request.header("Authorization", format!("Bearer {token}"));
        }
        let mut response =
            request.send(body.to_string()).map_err(|_| AccountError::Unreachable)?;
        let text = response.body_mut().with_config().limit(MOST_BYTES).read_to_string();
        Ok((response.status().as_u16(), text.map_err(|_| AccountError::Unreachable)?))
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .max_redirects(0)
        .user_agent("GitAtlas")
        .build()
        .into()
}

fn parsed<T: DeserializeOwned>(text: &str) -> Option<T> {
    serde_json::from_str(text).ok()
}

fn refused(status: u16, text: &str) -> AccountError {
    let answer: Option<Value> = parsed(text);
    let said = |name: &str| Some(answer.as_ref()?.get(name)?.as_str()?.to_owned());
    let said = said("error_description").or_else(|| said("message")).or_else(|| said("error"));
    AccountError::Refused(said.unwrap_or_else(|| format!("HTTP {status}")))
}

#[cfg(test)]
mod tests {
    use std::{
        io::{BufRead as _, BufReader, Read as _, Write as _},
        net::TcpListener,
        thread::{self, JoinHandle},
    };

    use super::*;

    /// Answers each request with the next answer, and gives the requests back.
    fn server(answers: Vec<(u16, &'static str)>) -> (String, JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let running = thread::spawn(move || {
            let answer = |(status, body): (u16, &str)| {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let (mut request, mut length) = (String::new(), 0);
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if let Some(size) = line.to_lowercase().strip_prefix("content-length:") {
                        length = size.trim().parse().unwrap();
                    }
                    if line == "\r\n" {
                        break;
                    }
                    request.push_str(&line);
                }
                let mut body_bytes = vec![0; length];
                reader.read_exact(&mut body_bytes).unwrap();
                request.push_str(str::from_utf8(&body_bytes).unwrap());
                let size = body.len();
                let head = format!("HTTP/1.1 {status} X\r\nConnection: close\r\n");
                write!(stream, "{head}Content-Length: {size}\r\n\r\n{body}").unwrap();
                request
            };
            answers.into_iter().map(answer).collect()
        });
        (address, running)
    }

    const CODE: &str = r#"{"device_code":"segredo","user_code":"WDJB-MJHT","expires_in":900,
        "verification_uri":"https://github.com/login/device","interval":5}"#;

    #[test]
    fn the_key_goes_to_the_account_with_a_permission_from_the_browser() {
        let (address, requests) = server(vec![
            (200, CODE),
            (200, r#"{"error":"authorization_pending"}"#),
            (200, r#"{"error":"slow_down","interval":10}"#),
            (200, r#"{"access_token":"abc"}"#),
            (201, "{}"),
            (422, r#"{"errors":[{"message":"key is already in use"}],"message":"Failed"}"#),
            (422, r#"{"message":"Validation Failed"}"#),
        ]);
        let github = Authorizer::github("gitatlas", &address, &address);
        let code = github.start().unwrap();
        assert_eq!((code.user_code.as_str(), code.page()), ("WDJB-MJHT", &*code.verification_uri));
        assert!(!format!("{code:?}").contains("segredo"));
        assert!(matches!(github.poll(&code).unwrap(), Polled::Waiting(5)));
        assert!(matches!(github.poll(&code).unwrap(), Polled::Waiting(10)));
        let Polled::Allowed(token) = github.poll(&code).unwrap() else { panic!("sem permissão") };
        assert!(!format!("{token:?}").contains("abc"));
        github.send_key(&token, "ssh-ed25519 AAAA").unwrap();
        github.send_key(&token, "ssh-ed25519 AAAA").unwrap();
        let error = github.send_key(&token, "ssh-ed25519 AAAA").unwrap_err();
        assert!(error.to_string().contains("Validation Failed"));

        let requests = requests.join().unwrap();
        assert!(requests[0].contains(r#""scope":"write:public_key""#));
        assert!(requests[1].starts_with("POST /login/oauth/access_token"));
        assert!(requests[1].contains("segredo"));
        assert!(requests[4].starts_with("POST /user/keys"));
        assert!(requests[4].to_lowercase().contains("authorization: bearer abc"));
        assert!(requests[4].contains("ssh-ed25519 AAAA") && requests[4].contains("GitAtlas em "));
    }

    #[test]
    fn a_refusal_is_explained() {
        let (address, requests) = server(vec![
            (200, CODE),
            (400, r#"{"error":"access_denied"}"#),
            (400, r#"{"error":"expired_token"}"#),
            (401, r#"{"error":"invalid_client","error_description":"Client is unknown"}"#),
            (502, "<html>"),
        ]);
        let gitlab = Authorizer::gitlab("gitatlas", &address);
        let code = gitlab.start().unwrap();
        assert!(matches!(gitlab.poll(&code), Err(AccountError::Denied)));
        assert!(matches!(gitlab.poll(&code), Err(AccountError::CodeExpired)));
        let error = gitlab.start().unwrap_err().to_string();
        assert!(error.contains("Client is unknown"), "{error}");
        assert!(gitlab.start().unwrap_err().to_string().contains("HTTP 502"));
        assert!(requests.join().unwrap()[0].starts_with("POST /oauth/authorize_device"));
        assert!(matches!(gitlab.start(), Err(AccountError::Unreachable)));
        assert!(Authorizer::of(Site::Bitbucket).is_none());
    }
}
