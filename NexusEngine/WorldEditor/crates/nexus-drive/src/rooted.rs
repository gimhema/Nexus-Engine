//! 루트 폴더에 갇힌 드라이브 — 공개 API 는 이것뿐이다.
//!
//! - 시작점은 **이름으로 찾은 루트 폴더 하나**다(같은 이름이 여럿이면 거절 — 어느 쪽인지 모르는 채로 쓰지 않는다).
//! - 경로는 루트 기준 이름 목록([`RemotePath`])이고, 칸마다 [`check_name`] 을 통과해야 만들어진다.
//! - 파일 ID 는 루트에서 아래로 훑어 **이 구조체 안에서만** 얻는다. 밖에서 ID 를 받는 길이 없으므로 루트 밖을 가리킬 수 없다.
//! - 드라이브의 이름이 쓸 수 없는 이름이면 목록에는 보이되(`usable == false`) 받기·열기는 거절한다.

use std::collections::HashMap;

use crate::api::{self, FOLDER_MIME, RawFile};
use crate::names::check_name;
use crate::{DriveError, Result, Session};

/// 루트 기준 경로 — 빈 목록이 루트다.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RemotePath(Vec<String>);

impl RemotePath {
    /// 루트.
    pub fn root() -> Self {
        Self(Vec::new())
    }

    /// 이름들로 만든다 — 하나라도 쓸 수 없으면 거절.
    pub fn new<I, S>(parts: I) -> Result<Self>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let parts: Vec<String> = parts.into_iter().map(Into::into).collect();
        for p in &parts {
            check_name(p)?;
        }
        Ok(Self(parts))
    }

    /// `a/b/c` 형식에서 — 빈 칸은 건너뛴다.
    pub fn parse(s: &str) -> Result<Self> {
        Self::new(s.split(['/', '\\']).filter(|p| !p.is_empty()))
    }

    /// 한 칸 아래.
    pub fn join(&self, name: &str) -> Result<Self> {
        check_name(name)?;
        let mut parts = self.0.clone();
        parts.push(name.to_owned());
        Ok(Self(parts))
    }

    /// 한 칸 위 (루트면 루트).
    pub fn parent(&self) -> Self {
        let mut parts = self.0.clone();
        parts.pop();
        Self(parts)
    }

    pub fn is_root(&self) -> bool {
        self.0.is_empty()
    }

    pub fn parts(&self) -> &[String] {
        &self.0
    }

    pub fn name(&self) -> Option<&str> {
        self.0.last().map(String::as_str)
    }
}

impl std::fmt::Display for RemotePath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "/{}", self.0.join("/"))
    }
}

/// 항목 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    Folder,
    File,
    /// 구글 문서·시트 같은 드라이브 전용 형식 — 내용을 그대로 받을 수 없다.
    GoogleDoc,
}

/// 폴더 안의 한 항목.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub kind: EntryKind,
    pub size: Option<u64>,
    /// RFC 3339 (`2026-12-12T03:04:05.000Z`).
    pub modified: Option<String>,
    pub md5: Option<String>,
    /// 이름이 로컬 경로로 쓸 수 있는가 — 아니면 받기·열기를 거절한다.
    pub usable: bool,
    /// 같은 폴더에 같은 이름이 또 있다 — 드라이브는 허용하지만 로컬은 아니다. 처음 것만 쓴다.
    pub duplicate: bool,
}

impl Entry {
    fn from_raw(raw: &RawFile) -> Self {
        let kind = if raw.mime_type == FOLDER_MIME {
            EntryKind::Folder
        } else if raw.mime_type.starts_with("application/vnd.google-apps.") {
            EntryKind::GoogleDoc
        } else {
            EntryKind::File
        };
        Self {
            name: raw.name.clone(),
            kind,
            size: raw.size.as_deref().and_then(|s| s.parse().ok()),
            modified: raw.modified_time.clone(),
            md5: raw.md5_checksum.clone(),
            usable: check_name(&raw.name).is_ok(),
            duplicate: false,
        }
    }
}

/// 루트 폴더에 갇힌 드라이브 연결. 세션(토큰)을 품고 있으며 메모리에만 있다.
#[derive(Debug)]
pub struct Rooted {
    session: Session,
    root_name: String,
    /// 폴더 경로 → ID. 루트에서 훑어 내려가며 채운다.
    folders: HashMap<RemotePath, String>,
}

impl Rooted {
    /// 이름이 `root_name` 인 폴더를 루트로 연다. 없으면 [`DriveError::NotFound`], 여럿이면 거절.
    pub fn open(
        mut session: Session,
        root_name: &str,
    ) -> std::result::Result<Self, Box<(Session, DriveError)>> {
        if let Err(e) = check_name(root_name) {
            return Err(Box::new((session, e)));
        }
        let found = match api::folders_named(&mut session, root_name) {
            Ok(f) => f,
            Err(e) => return Err(Box::new((session, e))),
        };
        match found.as_slice() {
            [one] => {
                let id = one.id.clone();
                Ok(Self::with_root(session, root_name, id))
            }
            [] => Err(Box::new((
                session,
                DriveError::NotFound(format!("드라이브에 '{root_name}' 폴더가 없습니다")),
            ))),
            many => Err(Box::new((
                session,
                DriveError::BadName(format!(
                    "'{root_name}' 폴더가 {}개 있습니다 — 하나만 남기거나 이름을 바꾸세요",
                    many.len()
                )),
            ))),
        }
    }

    /// 내 드라이브 최상위에 루트 폴더를 만들어 연다 (없을 때만 부른다).
    pub fn create(
        mut session: Session,
        root_name: &str,
    ) -> std::result::Result<Self, Box<(Session, DriveError)>> {
        if let Err(e) = check_name(root_name) {
            return Err(Box::new((session, e)));
        }
        match api::create_folder(&mut session, "root", root_name) {
            Ok(f) => Ok(Self::with_root(session, root_name, f.id)),
            Err(e) => Err(Box::new((session, e))),
        }
    }

    fn with_root(session: Session, root_name: &str, id: String) -> Self {
        let mut folders = HashMap::new();
        folders.insert(RemotePath::root(), id);
        Self {
            session,
            root_name: root_name.to_owned(),
            folders,
        }
    }

    pub fn root_name(&self) -> &str {
        &self.root_name
    }

    /// 로그인한 계정 `(이름, 이메일)`.
    pub fn account(&mut self) -> Result<(String, String)> {
        api::about(&mut self.session)
    }

    /// 세션을 돌려받는다 (로그아웃할 때 폐기하려고).
    pub fn into_session(self) -> Session {
        self.session
    }

    /// 경로의 폴더 ID — 루트에서 훑어 내려간다.
    fn folder_id(&mut self, path: &RemotePath) -> Result<String> {
        if let Some(id) = self.folders.get(path) {
            return Ok(id.clone());
        }
        let parent_id = self.folder_id(&path.parent())?;
        let name = path.name().unwrap_or_default();
        let kids = api::children(&mut self.session, &parent_id)?;
        let id = kids
            .iter()
            .find(|f| f.name == name && f.mime_type == FOLDER_MIME)
            .map(|f| f.id.clone())
            .ok_or_else(|| DriveError::NotFound(format!("폴더 {path}")))?;
        self.folders.insert(path.clone(), id.clone());
        Ok(id)
    }

    fn raw_children(&mut self, path: &RemotePath) -> Result<Vec<RawFile>> {
        let id = self.folder_id(path)?;
        let kids = api::children(&mut self.session, &id)?;
        for k in &kids {
            if k.mime_type == FOLDER_MIME
                && check_name(&k.name).is_ok()
                && let Ok(p) = path.join(&k.name)
            {
                self.folders.entry(p).or_insert_with(|| k.id.clone());
            }
        }
        Ok(kids)
    }

    /// 폴더 안 목록 — 폴더 먼저, 이름 순.
    pub fn list(&mut self, path: &RemotePath) -> Result<Vec<Entry>> {
        let kids = self.raw_children(path)?;
        let mut out: Vec<Entry> = kids.iter().map(Entry::from_raw).collect();
        let mut seen: HashMap<String, usize> = HashMap::new();
        for e in &out {
            *seen.entry(e.name.clone()).or_default() += 1;
        }
        for e in &mut out {
            e.duplicate = seen[&e.name] > 1;
        }
        out.sort_by(|a, b| {
            (a.kind != EntryKind::Folder, &a.name).cmp(&(b.kind != EntryKind::Folder, &b.name))
        });
        Ok(out)
    }

    /// 파일 하나를 받는다 — 받은 바이트 수.
    pub fn download(&mut self, path: &RemotePath, out: &mut dyn std::io::Write) -> Result<u64> {
        let name = path
            .name()
            .ok_or_else(|| DriveError::BadName("루트는 파일이 아닙니다".into()))?
            .to_owned();
        let kids = self.raw_children(&path.parent())?;
        let file = kids
            .iter()
            .find(|f| f.name == name && f.mime_type != FOLDER_MIME)
            .ok_or_else(|| DriveError::NotFound(format!("파일 {path}")))?;
        if file.mime_type.starts_with("application/vnd.google-apps.") {
            return Err(DriveError::BadName(format!(
                "{path} 은 구글 문서 형식이라 받을 수 없습니다"
            )));
        }
        let id = file.id.clone();
        api::download(&mut self.session, &id, out)
    }

    /// 폴더가 없으면 만든다 (중간 폴더까지).
    pub fn ensure_dir(&mut self, path: &RemotePath) -> Result<()> {
        if self.folder_id(path).is_ok() {
            return Ok(());
        }
        let parent = path.parent();
        self.ensure_dir(&parent)?;
        let parent_id = self.folder_id(&parent)?;
        // 위 folder_id 가 실패했어도 그 사이 목록에 생겼을 수 있다 — 한 번 더 본다.
        if self.raw_children(&parent).is_ok() && self.folders.contains_key(path) {
            return Ok(());
        }
        let name = path.name().unwrap_or_default();
        let made = api::create_folder(&mut self.session, &parent_id, name)?;
        self.folders.insert(path.clone(), made.id);
        Ok(())
    }

    /// `dir` 폴더에 `name` 으로 올린다 — 같은 이름 파일이 있으면 새 버전으로 갱신. 폴더는 없으면 만든다.
    pub fn upload(&mut self, dir: &RemotePath, name: &str, bytes: &[u8]) -> Result<()> {
        check_name(name)?;
        self.ensure_dir(dir)?;
        let parent_id = self.folder_id(dir)?;
        let kids = self.raw_children(dir)?;
        if kids
            .iter()
            .any(|f| f.name == name && f.mime_type == FOLDER_MIME)
        {
            return Err(DriveError::BadName(format!("{dir}/{name} 은 폴더입니다")));
        }
        let existing = kids
            .iter()
            .find(|f| f.name == name && !f.mime_type.starts_with("application/vnd.google-apps."))
            .map(|f| f.id.clone());
        api::upload(
            &mut self.session,
            &parent_id,
            name,
            existing.as_deref(),
            bytes,
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_paths_cannot_climb_out() {
        assert!(RemotePath::parse("a/../b").is_err());
        assert!(RemotePath::parse("../x").is_err());
        assert!(RemotePath::root().join("..").is_err());
        assert!(RemotePath::root().join("a/b").is_err());
        let p = RemotePath::parse("/sprites//iso/").unwrap();
        assert_eq!(p.parts(), ["sprites", "iso"]);
        assert_eq!(p.to_string(), "/sprites/iso");
        assert_eq!(p.parent().parent(), RemotePath::root());
        assert!(RemotePath::root().parent().is_root());
    }

    #[test]
    fn google_docs_and_bad_names_are_marked() {
        let raw = |name: &str, mime: &str| RawFile {
            id: "x".into(),
            name: name.into(),
            mime_type: mime.into(),
            size: Some("12".into()),
            modified_time: None,
            md5_checksum: None,
        };
        let doc = Entry::from_raw(&raw("메모", "application/vnd.google-apps.document"));
        assert_eq!(doc.kind, EntryKind::GoogleDoc);
        let bad = Entry::from_raw(&raw("a/b.png", "image/png"));
        assert!(!bad.usable);
        assert_eq!(bad.size, Some(12));
        assert_eq!(
            Entry::from_raw(&raw("d", FOLDER_MIME)).kind,
            EntryKind::Folder
        );
    }
}
