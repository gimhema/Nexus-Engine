//! UI 크레이트 오류 타입.

use std::fmt;

/// UI 파일 읽기·검사·글자 아틀라스 생성 중 생기는 오류.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiError {
    /// RON·JSON 구문이나 형식 오류.
    Format(String),
    /// 지원하지 않는 파일 버전.
    UnsupportedVersion { found: u32, expected: u32 },
    /// 구조 검사 실패 (빈 이름, 중복 id, 잘못된 값 범위 등).
    Invalid(String),
    /// 글자 래스터·텍스처 업로드 오류.
    Render(String),
}

impl fmt::Display for UiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Format(m) => write!(f, "형식 오류: {m}"),
            Self::UnsupportedVersion { found, expected } => {
                write!(
                    f,
                    "형식 버전 {found} 은(는) 지원하지 않음 (지원 버전: {expected})"
                )
            }
            Self::Invalid(m) => write!(f, "올바르지 않은 UI 데이터: {m}"),
            Self::Render(m) => write!(f, "UI 렌더 오류: {m}"),
        }
    }
}

impl std::error::Error for UiError {}
