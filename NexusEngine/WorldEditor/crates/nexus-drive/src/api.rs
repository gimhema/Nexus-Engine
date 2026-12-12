//! Drive REST v3 호출 — 파일 ID 를 다루므로 **크레이트 밖에 내보내지 않는다** ([`crate::Rooted`] 만 쓴다).

use std::io::Read;

use serde::Deserialize;

use crate::names::{escape_query, percent_encode};
use crate::{DriveError, Result, Session};

const FILES: &str = "https://www.googleapis.com/drive/v3/files";
const UPLOAD: &str = "https://www.googleapis.com/upload/drive/v3/files";
pub(crate) const FOLDER_MIME: &str = "application/vnd.google-apps.folder";
const FIELDS: &str = "id,name,mimeType,size,modifiedTime,md5Checksum";

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RawFile {
    pub id: String,
    pub name: String,
    pub mime_type: String,
    #[serde(default)]
    pub size: Option<String>,
    #[serde(default)]
    pub modified_time: Option<String>,
    #[serde(default)]
    pub md5_checksum: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileList {
    #[serde(default)]
    files: Vec<RawFile>,
    #[serde(default)]
    next_page_token: Option<String>,
}

#[derive(Deserialize)]
struct About {
    user: AboutUser,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AboutUser {
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    email_address: String,
}

/// 오류 응답을 읽어 [`DriveError::Http`] 로.
fn check(mut resp: ureq::http::Response<ureq::Body>) -> Result<ureq::http::Response<ureq::Body>> {
    let status = resp.status().as_u16();
    if (200..300).contains(&status) {
        return Ok(resp);
    }
    let text = resp.body_mut().read_to_string().unwrap_or_default();
    let message = serde_json::from_str::<serde_json::Value>(&text)
        .ok()
        .and_then(|v| v["error"]["message"].as_str().map(str::to_owned))
        .unwrap_or(text);
    Err(DriveError::Http { status, message })
}

fn json<T: for<'de> Deserialize<'de>>(resp: ureq::http::Response<ureq::Body>) -> Result<T> {
    let mut resp = check(resp)?;
    let text = resp
        .body_mut()
        .with_config()
        .limit(64 * 1024 * 1024)
        .read_to_string()?;
    serde_json::from_str(&text).map_err(|e| DriveError::Net(format!("응답 해석 실패: {e}")))
}

/// 로그인한 계정 — `(이름, 이메일)`. 화면에 누구로 로그인했는지 보여 줄 때만 쓴다.
pub(crate) fn about(s: &mut Session) -> Result<(String, String)> {
    let auth = s.bearer()?;
    let resp = s
        .agent()
        .get("https://www.googleapis.com/drive/v3/about?fields=user(displayName,emailAddress)")
        .header("Authorization", &auth)
        .call()?;
    let a: About = json(resp)?;
    Ok((a.user.display_name, a.user.email_address))
}

/// 검색식으로 찾기 — 페이지를 끝까지 넘긴다.
pub(crate) fn search(s: &mut Session, q: &str) -> Result<Vec<RawFile>> {
    let mut out = Vec::new();
    let mut page: Option<String> = None;
    loop {
        let auth = s.bearer()?;
        let mut url = format!(
            "{FILES}?q={}&fields={}&pageSize=1000&orderBy=folder,name&supportsAllDrives=true&includeItemsFromAllDrives=true",
            percent_encode(q),
            percent_encode(&format!("nextPageToken,files({FIELDS})")),
        );
        if let Some(p) = &page {
            url.push_str(&format!("&pageToken={}", percent_encode(p)));
        }
        let resp = s.agent().get(&url).header("Authorization", &auth).call()?;
        let list: FileList = json(resp)?;
        out.extend(list.files);
        match list.next_page_token {
            Some(p) => page = Some(p),
            None => return Ok(out),
        }
    }
}

/// 이름이 `name` 인 폴더들 (휴지통 제외).
pub(crate) fn folders_named(s: &mut Session, name: &str) -> Result<Vec<RawFile>> {
    search(
        s,
        &format!(
            "name = '{}' and mimeType = '{FOLDER_MIME}' and trashed = false",
            escape_query(name)
        ),
    )
}

/// 폴더 바로 아래 (휴지통 제외).
pub(crate) fn children(s: &mut Session, folder_id: &str) -> Result<Vec<RawFile>> {
    search(
        s,
        &format!(
            "'{}' in parents and trashed = false",
            escape_query(folder_id)
        ),
    )
}

/// 파일 내용을 `out` 으로 흘려 받는다 — 받은 바이트 수.
pub(crate) fn download(
    s: &mut Session,
    file_id: &str,
    out: &mut dyn std::io::Write,
) -> Result<u64> {
    let auth = s.bearer()?;
    let url = format!(
        "{FILES}/{}?alt=media&supportsAllDrives=true",
        percent_encode(file_id)
    );
    let mut resp = check(s.agent().get(&url).header("Authorization", &auth).call()?)?;
    let mut reader = resp.body_mut().with_config().limit(u64::MAX).reader();
    let n = std::io::copy(&mut reader as &mut dyn Read, out)?;
    Ok(n)
}

/// 폴더 만들기.
pub(crate) fn create_folder(s: &mut Session, parent: &str, name: &str) -> Result<RawFile> {
    let auth = s.bearer()?;
    let body = serde_json::json!({ "name": name, "mimeType": FOLDER_MIME, "parents": [parent] });
    let url = format!(
        "{FILES}?supportsAllDrives=true&fields={}",
        percent_encode(FIELDS)
    );
    let resp = s
        .agent()
        .post(&url)
        .header("Authorization", &auth)
        .header("Content-Type", "application/json; charset=UTF-8")
        .send(body.to_string())?;
    json(resp)
}

/// 올리기 — `existing` 이 있으면 그 파일의 새 버전, 없으면 `parent` 아래 새 파일.
/// 크기 제한이 없는 재개 가능(resumable) 업로드를 한 번의 PUT 으로 쓴다.
pub(crate) fn upload(
    s: &mut Session,
    parent: &str,
    name: &str,
    existing: Option<&str>,
    bytes: &[u8],
) -> Result<RawFile> {
    let auth = s.bearer()?;
    let fields = percent_encode(FIELDS);
    let start = match existing {
        Some(id) => s
            .agent()
            .patch(&format!(
                "{UPLOAD}/{}?uploadType=resumable&supportsAllDrives=true&fields={fields}",
                percent_encode(id)
            ))
            .header("Authorization", &auth)
            .header("Content-Type", "application/json; charset=UTF-8")
            .send("{}")?,
        None => {
            let meta = serde_json::json!({ "name": name, "parents": [parent] });
            s.agent()
                .post(&format!(
                    "{UPLOAD}?uploadType=resumable&supportsAllDrives=true&fields={fields}"
                ))
                .header("Authorization", &auth)
                .header("Content-Type", "application/json; charset=UTF-8")
                .send(meta.to_string())?
        }
    };
    let start = check(start)?;
    let location = start
        .headers()
        .get("location")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| DriveError::Net("업로드 주소를 받지 못했습니다".into()))?
        .to_owned();
    let resp = s
        .agent()
        .put(&location)
        .header("Authorization", &auth)
        .send(bytes)
        // 업로드 세션 주소(upload_id)는 인증 없이 쓸 수 있는 값이라 오류 문장에 싣지 않는다.
        .map_err(|e| DriveError::Net(format!("업로드 전송 실패 ({})", error_kind(&e))))?;
    json(resp)
}

/// 오류 종류만 — 주소가 섞일 수 있는 원문 대신.
fn error_kind(e: &ureq::Error) -> &'static str {
    match e {
        ureq::Error::Timeout(_) => "시간 초과",
        ureq::Error::Io(_) => "연결 끊김",
        ureq::Error::HostNotFound => "서버를 찾지 못함",
        _ => "네트워크 오류",
    }
}
