//! 애셋 드라이브 — 구글 드라이브의 **한 폴더**(기본 `WorldAssets`)를 애셋 저장소로 쓴다.
//!
//! | | |
//! |---|---|
//! | 로그인 | OAuth 2.0 데스크톱 방식 — 시스템 브라우저 + `127.0.0.1` 루프백 + PKCE(S256) ([`oauth`]) |
//! | 토큰 | **메모리에만** 둔다. 디스크·로그 어디에도 쓰지 않는다(사용자 결정 2026-12-12). [`Session`] 의 `Debug` 도 가린다 |
//! | 로그아웃 | 메모리의 토큰을 버리고 구글에 폐기(revoke)를 요청한다 ([`Session::revoke`]) |
//! | 계정 | 프로젝트는 계정을 모른다 — 매 로그인마다 계정 고르기 화면(`prompt=select_account`)이 뜬다 |
//! | 범위 제한 | 권한 범위는 `drive` 지만, 이 크레이트의 공개 API 는 **루트 폴더 아래만** 다룬다 ([`Rooted`]). 파일 ID 를 밖에서 받지 않고, 경로는 루트 기준 이름 목록뿐이며 이름은 [`check_name`] 을 통과해야 한다 |
//!
//! 모든 호출은 **블로킹**이다 — 부르는 쪽(에디터)이 작업 스레드에서 돌린다.
//! 렌더·시뮬레이션·게임 규칙은 전혀 모른다.

#![forbid(unsafe_code)]

mod api;
mod names;
pub mod oauth;
mod rooted;

pub use names::{check_name, md5_hex};
pub use oauth::{ClientConfig, Session};
pub use rooted::{Entry, EntryKind, RemotePath, Rooted};

/// 드라이브 작업 오류 — 사람이 읽을 한국어 문장.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DriveError {
    /// 네트워크 실패(연결·시간 초과).
    Net(String),
    /// 서버가 오류 상태로 답했다.
    Http { status: u16, message: String },
    /// 로그인 실패·거부.
    Auth(String),
    /// 사용자가 취소했다.
    Cancelled,
    /// 쓸 수 없는 이름·경로 — 루트 밖을 가리키거나 OS 에서 쓸 수 없는 이름.
    BadName(String),
    /// 찾지 못했다.
    NotFound(String),
    /// 로컬 파일 오류.
    Io(String),
}

impl std::fmt::Display for DriveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Net(m) => write!(f, "네트워크 오류: {m}"),
            Self::Http { status, message } => write!(f, "드라이브 오류 {status}: {message}"),
            Self::Auth(m) => write!(f, "로그인 실패: {m}"),
            Self::Cancelled => write!(f, "취소했습니다"),
            Self::BadName(m) => write!(f, "쓸 수 없는 이름: {m}"),
            Self::NotFound(m) => write!(f, "찾을 수 없음: {m}"),
            Self::Io(m) => write!(f, "파일 오류: {m}"),
        }
    }
}

impl std::error::Error for DriveError {}

impl From<std::io::Error> for DriveError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e.to_string())
    }
}

impl From<ureq::Error> for DriveError {
    fn from(e: ureq::Error) -> Self {
        Self::Net(e.to_string())
    }
}

/// 결과 별칭.
pub type Result<T> = std::result::Result<T, DriveError>;
