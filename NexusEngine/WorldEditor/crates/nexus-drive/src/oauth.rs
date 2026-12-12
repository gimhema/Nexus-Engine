//! 로그인 — OAuth 2.0 데스크톱(설치형 앱) 방식.
//!
//! 1. `127.0.0.1:임의포트` 에 잠깐 귀 기울인다 (이 PC 밖에서는 닿지 않는다).
//! 2. PKCE 검증값·`state` 를 만들어 시스템 브라우저로 구글 로그인 화면을 연다 (`prompt=select_account` — 매번 계정을 고른다).
//! 3. 브라우저가 루프백으로 돌려준 `code` 를 받아 `state` 를 확인하고 토큰으로 바꾼다.
//!
//! 받은 토큰은 [`Session`] 안 **메모리에만** 있다. 저장하는 함수가 없다.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::names::{percent_decode, percent_encode};
use crate::{DriveError, Result};

const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const REVOKE_URL: &str = "https://oauth2.googleapis.com/revoke";
/// 권한 범위 — 드라이브 전체. 루트 폴더 밖을 막는 것은 [`crate::Rooted`] 다.
pub const SCOPE: &str = "https://www.googleapis.com/auth/drive";
/// 브라우저에서 로그인을 끝낼 때까지 기다리는 시간.
const LOGIN_TIMEOUT: Duration = Duration::from_secs(300);
/// 만료 이만큼 전에 미리 갱신한다.
const REFRESH_MARGIN: Duration = Duration::from_secs(60);

/// OAuth 클라이언트 — Google Cloud 콘솔에서 만든 "데스크톱 앱" 클라이언트.
///
/// 계정 정보가 아니라 **이 에디터라는 앱**의 식별자다. 구글은 데스크톱 앱의 secret 을 비밀로 보지 않는다
/// (보호는 PKCE 가 한다). 그래도 실행 파일에 넣지 않고 부르는 쪽이 설정에서 읽어 넘긴다.
#[derive(Clone, PartialEq, Eq)]
pub struct ClientConfig {
    pub client_id: String,
    pub client_secret: String,
}

impl std::fmt::Debug for ClientConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClientConfig")
            .field("client_id", &self.client_id)
            .field("client_secret", &"<가림>")
            .finish()
    }
}

/// 로그인한 세션 — 토큰은 메모리에만 있다.
pub struct Session {
    config: ClientConfig,
    agent: ureq::Agent,
    access: String,
    refresh: Option<String>,
    expires_at: Instant,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("tokens", &"<가림>")
            .finish_non_exhaustive()
    }
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    expires_in: u64,
    #[serde(default)]
    refresh_token: Option<String>,
}

#[derive(Deserialize)]
struct ErrorResponse {
    #[serde(default)]
    error: String,
    #[serde(default)]
    error_description: String,
}

pub(crate) fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(15)))
        .build()
        .into()
}

fn random_token(bytes: usize) -> Result<String> {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).map_err(|e| DriveError::Auth(format!("난수 생성 실패: {e}")))?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(buf))
}

/// PKCE S256 — `BASE64URL(SHA256(verifier))`.
fn challenge(verifier: &str) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

/// 로그인 화면 주소.
fn auth_url(config: &ClientConfig, redirect: &str, challenge: &str, state: &str) -> String {
    let params = [
        ("client_id", config.client_id.as_str()),
        ("redirect_uri", redirect),
        ("response_type", "code"),
        ("scope", SCOPE),
        ("code_challenge", challenge),
        ("code_challenge_method", "S256"),
        ("state", state),
        ("prompt", "select_account"),
    ];
    let query: Vec<String> = params
        .iter()
        .map(|(k, v)| format!("{k}={}", percent_encode(v)))
        .collect();
    format!("{AUTH_URL}?{}", query.join("&"))
}

/// 요청 첫 줄(`GET /?code=…&state=… HTTP/1.1`)에서 질의 값을 뽑는다.
fn parse_callback(request_line: &str) -> Option<Vec<(String, String)>> {
    let target = request_line.split_whitespace().nth(1)?;
    let query = target.split_once('?')?.1;
    Some(
        query
            .split('&')
            .filter_map(|kv| kv.split_once('='))
            .map(|(k, v)| (percent_decode(k), percent_decode(v)))
            .collect(),
    )
}

fn respond(stream: &mut TcpStream, status: &str, message: &str) {
    let body = format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>Nexus 애셋 드라이브</title></head>\
         <body style=\"font-family:sans-serif;padding:3em\"><h2>{message}</h2>\
         <p>이 창은 닫아도 됩니다. 에디터로 돌아가세요.</p></body></html>"
    );
    let reply = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(reply.as_bytes());
}

fn read_request_line(stream: &mut TcpStream) -> Option<String> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") && buf.len() < 16 * 1024 {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let text = String::from_utf8_lossy(&buf);
    text.lines().next().map(str::to_owned)
}

/// 루프백에서 브라우저의 돌아옴을 기다린다 — `code` 를 돌려준다.
fn wait_for_code(listener: &TcpListener, state: &str, cancel: &AtomicBool) -> Result<String> {
    let deadline = Instant::now() + LOGIN_TIMEOUT;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(DriveError::Cancelled);
        }
        if Instant::now() > deadline {
            return Err(DriveError::Auth(
                "시간 안에 로그인을 끝내지 않았습니다".into(),
            ));
        }
        let (mut stream, _) = match listener.accept() {
            Ok(s) => s,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        let Some(line) = read_request_line(&mut stream) else {
            continue;
        };
        // 파비콘 같은 다른 요청은 무시하고 계속 기다린다.
        let Some(params) = parse_callback(&line) else {
            respond(&mut stream, "404 Not Found", "기다리는 중");
            continue;
        };
        let get = |k: &str| params.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
        if get("state").as_deref() != Some(state) {
            respond(&mut stream, "400 Bad Request", "잘못된 응답 (state 불일치)");
            return Err(DriveError::Auth(
                "state 가 맞지 않습니다 — 다시 로그인하세요".into(),
            ));
        }
        if let Some(err) = get("error") {
            respond(&mut stream, "200 OK", "로그인이 취소되었습니다");
            return Err(DriveError::Auth(format!("구글이 거절함: {err}")));
        }
        let Some(code) = get("code") else {
            respond(&mut stream, "400 Bad Request", "잘못된 응답");
            return Err(DriveError::Auth("인증 코드가 없습니다".into()));
        };
        respond(&mut stream, "200 OK", "로그인했습니다");
        return Ok(code);
    }
}

fn token_request(agent: &ureq::Agent, form: &[(&str, &str)]) -> Result<TokenResponse> {
    let mut resp = agent.post(TOKEN_URL).send_form(form.iter().copied())?;
    let status = resp.status().as_u16();
    let text = resp.body_mut().read_to_string()?;
    if status != 200 {
        let detail = serde_json::from_str::<ErrorResponse>(&text)
            .map(|e| format!("{} {}", e.error, e.error_description))
            .unwrap_or(text);
        return Err(DriveError::Auth(format!(
            "토큰 요청 {status}: {}",
            detail.trim()
        )));
    }
    serde_json::from_str(&text).map_err(|e| DriveError::Auth(format!("토큰 응답 해석 실패: {e}")))
}

impl Session {
    /// 브라우저로 로그인한다 — 끝날 때까지(최대 5분) 블록한다. `cancel` 이 서면 그만둔다.
    ///
    /// `open` 은 로그인 주소를 받는다. 기본 브라우저를 열지 못하면 사람이 주소를 복사하도록 보여 줄 수 있게 넘긴다.
    pub fn login(
        config: ClientConfig,
        cancel: Arc<AtomicBool>,
        open: impl FnOnce(&str),
    ) -> Result<Self> {
        if config.client_id.trim().is_empty() {
            return Err(DriveError::Auth(
                "OAuth 클라이언트 ID 가 설정되지 않았습니다".into(),
            ));
        }
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let redirect = format!("http://127.0.0.1:{port}");
        let verifier = random_token(48)?;
        let state = random_token(24)?;
        let url = auth_url(&config, &redirect, &challenge(&verifier), &state);
        open(&url);
        let code = wait_for_code(&listener, &state, &cancel)?;
        drop(listener);

        let agent = agent();
        let token = token_request(
            &agent,
            &[
                ("client_id", &config.client_id),
                ("client_secret", &config.client_secret),
                ("code", &code),
                ("code_verifier", &verifier),
                ("grant_type", "authorization_code"),
                ("redirect_uri", &redirect),
            ],
        )?;
        Ok(Self {
            config,
            agent,
            expires_at: Instant::now() + Duration::from_secs(token.expires_in.max(60)),
            access: token.access_token,
            refresh: token.refresh_token,
        })
    }

    /// 기본 브라우저로 주소를 연다 — 실패하면 `false`.
    pub fn open_browser(url: &str) -> bool {
        webbrowser::open(url).is_ok()
    }

    pub(crate) fn agent(&self) -> &ureq::Agent {
        &self.agent
    }

    /// 지금 쓸 액세스 토큰 — 곧 만료되면 리프레시 토큰(메모리)으로 갱신한다.
    pub(crate) fn bearer(&mut self) -> Result<String> {
        if Instant::now() + REFRESH_MARGIN >= self.expires_at {
            let Some(refresh) = self.refresh.clone() else {
                return Err(DriveError::Auth(
                    "세션이 만료되었습니다 — 다시 로그인하세요".into(),
                ));
            };
            let token = token_request(
                &self.agent,
                &[
                    ("client_id", &self.config.client_id),
                    ("client_secret", &self.config.client_secret),
                    ("refresh_token", &refresh),
                    ("grant_type", "refresh_token"),
                ],
            )?;
            self.access = token.access_token;
            self.expires_at = Instant::now() + Duration::from_secs(token.expires_in.max(60));
            if token.refresh_token.is_some() {
                self.refresh = token.refresh_token;
            }
        }
        Ok(format!("Bearer {}", self.access))
    }

    /// 로그아웃 — 구글에 토큰 폐기를 요청하고 세션을 버린다. 요청이 실패해도 세션은 버려진다.
    pub fn revoke(self) -> Result<()> {
        let token = self.refresh.as_deref().unwrap_or(&self.access);
        let mut resp = self.agent.post(REVOKE_URL).send_form([("token", token)])?;
        let status = resp.status().as_u16();
        if status == 200 {
            Ok(())
        } else {
            let text = resp.body_mut().read_to_string().unwrap_or_default();
            Err(DriveError::Http {
                status,
                message: text,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_challenge_matches_rfc7636_example() {
        // RFC 7636 부록 B.
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn callback_query_is_parsed() {
        let p = parse_callback("GET /?state=ab%2Dc&code=4%2F0xyz&scope=x HTTP/1.1").unwrap();
        assert!(p.contains(&("code".into(), "4/0xyz".into())));
        assert!(p.contains(&("state".into(), "ab-c".into())));
        assert!(parse_callback("GET /favicon.ico HTTP/1.1").is_none());
    }

    #[test]
    fn auth_url_carries_pkce_and_account_picker() {
        let cfg = ClientConfig {
            client_id: "id.apps".into(),
            client_secret: "s".into(),
        };
        let url = auth_url(&cfg, "http://127.0.0.1:5000", "CH", "ST");
        assert!(url.starts_with(AUTH_URL));
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains("prompt=select_account"));
        assert!(url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A5000"));
        assert!(!url.contains("client_secret"));
    }

    #[test]
    fn debug_hides_secrets() {
        let cfg = ClientConfig {
            client_id: "id".into(),
            client_secret: "TOPSECRET".into(),
        };
        assert!(!format!("{cfg:?}").contains("TOPSECRET"));
    }
}
