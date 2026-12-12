//! 애셋 드라이브 창 — 구글 드라이브의 루트 폴더(`WorldAssets`)와 프로젝트의 `assets/` 를 나란히 보고 받고 올린다.
//!
//! | | |
//! |---|---|
//! | 대응 | 드라이브 `WorldAssets/<경로>` ↔ 프로젝트 `assets/<경로>` — 같은 경로끼리 짝이다 |
//! | 루트 이름 | `data/project.ron` 의 `drive_root` (없으면 [`DEFAULT_ROOT`]) |
//! | OAuth 클라이언트 | 환경변수 `NEXUS_DRIVE_CLIENT_ID`·`NEXUS_DRIVE_CLIENT_SECRET`, 없으면 사용자 설정 폴더의 `drive_client.ron` ([`load_client`]) — 앱 식별자이지 계정 정보가 아니다 |
//! | 토큰 | 작업 스레드 안 **메모리에만**. 에디터를 끄면 사라진다 — 매번 로그인 (사용자 결정 2026-12-12) |
//! | 상태 | 파일마다 MD5 로 비교 — 같음 / 다름 / 드라이브에만 / 로컬에만 |
//! | 덮어쓰기 | 로컬과 다른 파일을 받거나 폴더 통째로 받기·올리기는 한 번 더 묻는다 |
//!
//! 네트워크는 전부 작업 스레드 하나([`Worker`])에서 돈다 — 에디터 프레임은 멈추지 않는다.
//! 루트 밖을 막는 것은 `nexus_drive::Rooted` 다(파일 ID 를 밖에서 받지 않고, 이름은 검사를 통과해야 경로가 된다).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use nexus_drive::{
    ClientConfig, DriveError, Entry, EntryKind, RemotePath, Rooted, Session, check_name, md5_hex,
};
use nexus_render_wgpu::egui;
use serde::Deserialize;

/// 프로젝트가 정하지 않았을 때의 루트 폴더 이름.
pub(crate) const DEFAULT_ROOT: &str = "WorldAssets";
/// 드라이브 루트와 짝인 로컬 폴더 — 프로젝트 루트 기준.
pub(crate) const LOCAL_ROOT: &str = "assets";
const ENV_CLIENT_ID: &str = "NEXUS_DRIVE_CLIENT_ID";
const ENV_CLIENT_SECRET: &str = "NEXUS_DRIVE_CLIENT_SECRET";
/// 사용자 설정 폴더 안의 OAuth 클라이언트 파일.
pub(crate) const CLIENT_FILE: &str = "drive_client.ron";
/// 받는 중인 파일 꼬리 — 다 받은 뒤 원래 이름으로 바꾼다.
const PART_SUFFIX: &str = ".drive-part";

#[derive(Deserialize)]
struct ClientFile {
    client_id: String,
    #[serde(default)]
    client_secret: String,
}

/// OAuth 클라이언트를 읽는다 — 환경변수가 이긴다.
pub(crate) fn load_client() -> Result<ClientConfig, String> {
    if let Ok(id) = std::env::var(ENV_CLIENT_ID)
        && !id.trim().is_empty()
    {
        return Ok(ClientConfig {
            client_id: id.trim().to_owned(),
            client_secret: std::env::var(ENV_CLIENT_SECRET)
                .unwrap_or_default()
                .trim()
                .to_owned(),
        });
    }
    let path = crate::project::config_dir()
        .map(|d| d.join(CLIENT_FILE))
        .ok_or_else(|| "사용자 설정 폴더를 찾지 못했습니다".to_owned())?;
    let text = std::fs::read_to_string(&path).map_err(|_| {
        format!(
            "OAuth 클라이언트가 없습니다 — 환경변수 {ENV_CLIENT_ID}/{ENV_CLIENT_SECRET} 또는 {} 에 \
             (client_id: \"…\", client_secret: \"…\") 를 적으세요",
            path.display()
        )
    })?;
    let file: ClientFile = ron::from_str(&text)
        // 원문 오류는 파일 내용(secret)을 되풀이할 수 있어 위치만 알린다.
        .map_err(|e| {
            format!(
                "{}: 읽을 수 없음 — {}행 {}열 근처",
                path.display(),
                e.span.start.line,
                e.span.start.col
            )
        })?;
    if file.client_id.trim().is_empty() {
        return Err(format!("{}: client_id 가 비어 있습니다", path.display()));
    }
    Ok(ClientConfig {
        client_id: file.client_id.trim().to_owned(),
        client_secret: file.client_secret.trim().to_owned(),
    })
}

/// 프로젝트의 드라이브 설정 — `(루트 이름, 경로 대응)`.
pub(crate) fn drive_config() -> (String, Mapper) {
    let project = std::fs::read_to_string(crate::level::PROJECT_PATH)
        .ok()
        .and_then(|t| crate::level::read_project(&t).ok());
    let root = project
        .as_ref()
        .and_then(|p| p.drive_root.clone())
        .filter(|r| !r.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_ROOT.to_owned());
    let links = project.map(|p| p.drive_links).unwrap_or_default();
    (root, Mapper::new(PathBuf::from(LOCAL_ROOT), links))
}

/// 원격 경로 ↔ 로컬 경로 대응.
///
/// 기본은 루트 ↔ `assets/`. **링크**(`data/project.ron` 의 `drive_links: {"sprites": "../../../WorldCanvas/sprites"}`)는
/// 루트 바로 아래 폴더 하나를 다른 로컬 폴더에 잇는다 — 그 이름은 `assets/` 쪽에서 가려진다(`assets/sprites` 는 쓰지 않는다).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Mapper {
    base: PathBuf,
    links: Vec<(String, PathBuf)>,
}

impl Mapper {
    /// 이름이 쓸 수 없는 링크는 버린다.
    pub(crate) fn new(base: PathBuf, links: impl IntoIterator<Item = (String, String)>) -> Self {
        let links = links
            .into_iter()
            .filter(|(name, dir)| check_name(name).is_ok() && !dir.trim().is_empty())
            .map(|(name, dir)| (name, PathBuf::from(dir)))
            .collect();
        Self { base, links }
    }

    /// 루트 바로 아래 링크 이름이면 그 로컬 폴더.
    fn link(&self, name: &str) -> Option<&Path> {
        self.links
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, d)| d.as_path())
    }

    /// 원격 경로와 짝인 로컬 경로 — 이름은 이미 검사를 통과했다.
    pub(crate) fn local(&self, path: &RemotePath) -> PathBuf {
        let parts = path.parts();
        let (start, rest) = match parts.first().and_then(|n| self.link(n)) {
            Some(dir) => (dir.to_path_buf(), &parts[1..]),
            None => (self.base.clone(), parts),
        };
        rest.iter().fold(start, |p, n| p.join(n))
    }
}

// ── 작업 스레드 ──────────────────────────────────────────────────────────────

enum Job {
    Login {
        config: ClientConfig,
        root: String,
    },
    CreateRoot,
    List(RemotePath),
    /// `(경로, 폴더인가)` — 폴더면 안을 통째로.
    Download(Vec<(RemotePath, bool)>),
    Upload(Vec<(RemotePath, bool)>),
    Logout,
}

enum Reply {
    LoginUrl {
        url: String,
        opened: bool,
    },
    LoggedIn {
        account: String,
        root: String,
    },
    RootMissing(String),
    Listing(RemotePath, Vec<Entry>),
    Progress {
        label: String,
        done: usize,
        total: usize,
    },
    Finished {
        message: String,
        downloaded: bool,
    },
    Failed(String),
    LoggedOut(String),
}

#[derive(Debug)]
struct Worker {
    jobs: Sender<Job>,
    replies: Receiver<Reply>,
    cancel: Arc<AtomicBool>,
}

impl std::fmt::Debug for Job {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Job")
    }
}
impl std::fmt::Debug for Reply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Reply")
    }
}

impl Worker {
    fn spawn(mapper: Arc<Mutex<Mapper>>) -> Self {
        let (jobs, job_rx) = channel();
        let (reply_tx, replies) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        std::thread::Builder::new()
            .name("asset-drive".into())
            .spawn(move || run_worker(&job_rx, &reply_tx, &flag, &mapper))
            .expect("애셋 드라이브 스레드를 띄우지 못했습니다");
        Self {
            jobs,
            replies,
            cancel,
        }
    }
}

/// 작업 스레드 상태 — 세션은 여기에만 있다.
#[derive(Default)]
struct DriveState {
    rooted: Option<Rooted>,
    /// 루트 폴더가 없어 만들기를 기다리는 세션.
    pending: Option<(Session, String)>,
}

fn run_worker(
    jobs: &Receiver<Job>,
    tx: &Sender<Reply>,
    cancel: &Arc<AtomicBool>,
    mapper: &Mutex<Mapper>,
) {
    let mut state = DriveState::default();
    while let Ok(job) = jobs.recv() {
        cancel.store(false, Ordering::Relaxed);
        let base = mapper.lock().map(|m| m.clone()).unwrap_or_default();
        if let Err(e) = handle(job, &mut state, tx, cancel, &base) {
            let _ = tx.send(Reply::Failed(e.to_string()));
        }
    }
    // 창(에디터)이 사라졌다 — 세션은 여기서 메모리와 함께 사라진다.
}

fn handle(
    job: Job,
    st: &mut DriveState,
    tx: &Sender<Reply>,
    cancel: &Arc<AtomicBool>,
    base: &Mapper,
) -> nexus_drive::Result<()> {
    match job {
        Job::Login { config, root } => {
            if let Some(old) = st.rooted.take() {
                let _ = old.into_session().revoke();
            }
            st.pending = None;
            let session = Session::login(config, cancel.clone(), |url| {
                let opened = Session::open_browser(url);
                let _ = tx.send(Reply::LoginUrl {
                    url: url.to_owned(),
                    opened,
                });
            })?;
            open_root(st, session, &root, tx);
        }
        Job::CreateRoot => {
            let Some((session, root)) = st.pending.take() else {
                return Err(DriveError::Auth("로그인되어 있지 않습니다".into()));
            };
            match Rooted::create(session, &root) {
                Ok(r) => ready(st, r, tx),
                Err(b) => {
                    let (session, e) = *b;
                    st.pending = Some((session, root));
                    return Err(e);
                }
            }
        }
        Job::List(path) => {
            let r = rooted(st)?;
            let entries = r.list(&path)?;
            let _ = tx.send(Reply::Listing(path, entries));
        }
        Job::Download(items) => {
            let r = rooted(st)?;
            let mut files = Vec::new();
            for (path, is_dir) in items {
                if is_dir {
                    collect_remote(r, &path, &mut files, cancel)?;
                } else {
                    files.push(path);
                }
            }
            let total = files.len();
            let mut bytes = 0u64;
            for (i, path) in files.iter().enumerate() {
                if cancel.load(Ordering::Relaxed) {
                    return Err(DriveError::Cancelled);
                }
                let _ = tx.send(Reply::Progress {
                    label: format!("받는 중 {path}"),
                    done: i,
                    total,
                });
                bytes += download_one(r, base, path)?;
            }
            let _ = tx.send(Reply::Finished {
                message: format!("{total}개 파일을 받았습니다 ({})", human_size(bytes)),
                downloaded: true,
            });
        }
        Job::Upload(items) => {
            let r = rooted(st)?;
            let mut files = Vec::new();
            for (path, is_dir) in items {
                if is_dir {
                    collect_local(base, &path, &mut files)?;
                } else {
                    files.push(path);
                }
            }
            let total = files.len();
            let mut bytes = 0u64;
            for (i, path) in files.iter().enumerate() {
                if cancel.load(Ordering::Relaxed) {
                    return Err(DriveError::Cancelled);
                }
                let _ = tx.send(Reply::Progress {
                    label: format!("올리는 중 {path}"),
                    done: i,
                    total,
                });
                let data = std::fs::read(base.local(path))?;
                bytes += data.len() as u64;
                r.upload(&path.parent(), path.name().unwrap_or_default(), &data)?;
            }
            let _ = tx.send(Reply::Finished {
                message: format!("{total}개 파일을 올렸습니다 ({})", human_size(bytes)),
                downloaded: false,
            });
        }
        Job::Logout => {
            let session = st
                .rooted
                .take()
                .map(Rooted::into_session)
                .or_else(|| st.pending.take().map(|(s, _)| s));
            let message = match session {
                Some(s) => match s.revoke() {
                    Ok(()) => "로그아웃했습니다 — 토큰을 폐기했습니다".to_owned(),
                    Err(e) => format!(
                        "로그아웃했습니다 (토큰 폐기 요청 실패: {e} — 메모리에서는 지웠습니다)"
                    ),
                },
                None => "로그아웃했습니다".to_owned(),
            };
            let _ = tx.send(Reply::LoggedOut(message));
        }
    }
    Ok(())
}

fn rooted(st: &mut DriveState) -> nexus_drive::Result<&mut Rooted> {
    st.rooted
        .as_mut()
        .ok_or_else(|| DriveError::Auth("로그인되어 있지 않습니다".into()))
}

fn open_root(st: &mut DriveState, session: Session, root: &str, tx: &Sender<Reply>) {
    let err = match Rooted::open(session, root) {
        Ok(r) => return ready(st, r, tx),
        Err(b) => *b,
    };
    match err {
        (session, DriveError::NotFound(_)) => {
            st.pending = Some((session, root.to_owned()));
            let _ = tx.send(Reply::RootMissing(root.to_owned()));
        }
        (session, e) => {
            // 루트를 고를 수 없으면 세션을 쥐고 있을 이유가 없다 — 폐기한다.
            let _ = session.revoke();
            let _ = tx.send(Reply::Failed(e.to_string()));
            let _ = tx.send(Reply::LoggedOut("루트 폴더 문제로 로그아웃했습니다".into()));
        }
    }
}

fn ready(st: &mut DriveState, mut r: Rooted, tx: &Sender<Reply>) {
    let account = match r.account() {
        Ok((name, email)) if name.is_empty() => email,
        Ok((name, email)) => format!("{name} <{email}>"),
        Err(_) => "(계정 이름을 읽지 못함)".to_owned(),
    };
    let root = r.root_name().to_owned();
    let listing = r.list(&RemotePath::root());
    st.rooted = Some(r);
    let _ = tx.send(Reply::LoggedIn { account, root });
    match listing {
        Ok(entries) => {
            let _ = tx.send(Reply::Listing(RemotePath::root(), entries));
        }
        Err(e) => {
            let _ = tx.send(Reply::Failed(e.to_string()));
        }
    }
}

fn collect_remote(
    r: &mut Rooted,
    dir: &RemotePath,
    out: &mut Vec<RemotePath>,
    cancel: &AtomicBool,
) -> nexus_drive::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        return Err(DriveError::Cancelled);
    }
    let mut seen = std::collections::HashSet::new();
    for e in r.list(dir)? {
        // 쓸 수 없는 이름·구글 문서·같은 이름의 두 번째부터는 건너뛴다.
        if !e.usable || e.kind == EntryKind::GoogleDoc || !seen.insert(e.name.clone()) {
            continue;
        }
        let path = dir.join(&e.name)?;
        match e.kind {
            EntryKind::Folder => collect_remote(r, &path, out, cancel)?,
            EntryKind::File => out.push(path),
            EntryKind::GoogleDoc => {}
        }
    }
    Ok(())
}

fn collect_local(
    base: &Mapper,
    dir: &RemotePath,
    out: &mut Vec<RemotePath>,
) -> nexus_drive::Result<()> {
    let Ok(read) = std::fs::read_dir(base.local(dir)) else {
        return Ok(());
    };
    let mut names: Vec<(String, bool)> = read
        .flatten()
        .filter_map(|d| {
            let name = d.file_name().into_string().ok()?;
            let is_dir = d.file_type().ok()?.is_dir();
            Some((name, is_dir))
        })
        .filter(|(n, _)| check_name(n).is_ok() && !n.ends_with(PART_SUFFIX))
        // 루트에서는 링크 이름이 `assets/` 쪽을 가린다 — 링크 폴더는 아래에서 따로 넣는다.
        .filter(|(n, _)| !dir.is_root() || base.link(n).is_none())
        .collect();
    if dir.is_root() {
        for (link, local) in &base.links {
            if local.is_dir() {
                names.push((link.clone(), true));
            }
        }
    }
    names.sort();
    for (name, is_dir) in names {
        let path = dir.join(&name)?;
        if is_dir {
            collect_local(base, &path, out)?;
        } else {
            out.push(path);
        }
    }
    Ok(())
}

fn download_one(r: &mut Rooted, base: &Mapper, path: &RemotePath) -> nexus_drive::Result<u64> {
    let dest = base.local(path);
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut part = dest.clone().into_os_string();
    part.push(PART_SUFFIX);
    let part = PathBuf::from(part);
    let result = (|| {
        let mut file = std::io::BufWriter::new(std::fs::File::create(&part)?);
        let n = r.download(path, &mut file)?;
        std::io::Write::flush(&mut file)?;
        drop(file);
        std::fs::rename(&part, &dest)?;
        Ok(n)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

fn human_size(bytes: u64) -> String {
    #[allow(clippy::cast_precision_loss)]
    let b = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if b < 1024.0 * 1024.0 {
        format!("{:.1} KB", b / 1024.0)
    } else if b < 1024.0 * 1024.0 * 1024.0 {
        format!("{:.1} MB", b / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", b / (1024.0 * 1024.0 * 1024.0))
    }
}

// ── 창 ──────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
enum Status {
    LoggedOut,
    LoggingIn { url: Option<String>, opened: bool },
    RootMissing(String),
    Ready { account: String, root: String },
}

/// 로컬 폴더 안의 한 항목.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LocalEntry {
    pub(crate) name: String,
    pub(crate) is_dir: bool,
    pub(crate) size: u64,
    pub(crate) md5: Option<String>,
}

/// 한 줄의 비교 상태.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sync {
    Same,
    Differs,
    RemoteOnly,
    LocalOnly,
    Folder,
    GoogleDoc,
    BadName,
}

impl Sync {
    fn label(self) -> &'static str {
        match self {
            Self::Same => "같음",
            Self::Differs => "다름",
            Self::RemoteOnly => "드라이브에만",
            Self::LocalOnly => "로컬에만",
            Self::Folder => "폴더",
            Self::GoogleDoc => "구글 문서 (받기 불가)",
            Self::BadName => "이름 사용 불가",
        }
    }

    fn color(self) -> egui::Color32 {
        match self {
            Self::Same => egui::Color32::from_rgb(120, 200, 120),
            Self::Differs => egui::Color32::from_rgb(230, 190, 80),
            Self::RemoteOnly => egui::Color32::from_rgb(110, 170, 240),
            Self::LocalOnly => egui::Color32::from_rgb(200, 140, 230),
            Self::Folder => egui::Color32::GRAY,
            Self::GoogleDoc | Self::BadName => egui::Color32::from_rgb(220, 100, 100),
        }
    }
}

/// 한 줄 — 같은 이름의 원격·로컬 항목.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Row {
    pub(crate) name: String,
    pub(crate) remote: Option<Entry>,
    pub(crate) local: Option<LocalEntry>,
    pub(crate) sync: Sync,
}

impl Row {
    fn is_dir(&self) -> bool {
        self.remote
            .as_ref()
            .is_some_and(|e| e.kind == EntryKind::Folder)
            || self.local.as_ref().is_some_and(|l| l.is_dir)
    }
}

/// 원격·로컬 목록을 이름으로 맞춘다 — 폴더 먼저, 이름 순. 같은 이름 원격 항목은 처음 것만.
pub(crate) fn merge(remote: &[Entry], local: &[LocalEntry]) -> Vec<Row> {
    let mut names: Vec<&str> = remote
        .iter()
        .map(|e| e.name.as_str())
        .chain(local.iter().map(|l| l.name.as_str()))
        .collect();
    names.sort_unstable();
    names.dedup();
    let mut rows: Vec<Row> = names
        .into_iter()
        .map(|name| {
            let r = remote.iter().find(|e| e.name == name).cloned();
            let l = local.iter().find(|e| e.name == name).cloned();
            let sync = match (&r, &l) {
                (Some(r), _) if !r.usable => Sync::BadName,
                (Some(r), _) if r.kind == EntryKind::GoogleDoc => Sync::GoogleDoc,
                (Some(r), _) if r.kind == EntryKind::Folder => Sync::Folder,
                (_, Some(l)) if l.is_dir => Sync::Folder,
                (Some(r), Some(l)) => {
                    if r.md5.is_some() && r.md5 == l.md5 {
                        Sync::Same
                    } else {
                        Sync::Differs
                    }
                }
                (Some(_), None) => Sync::RemoteOnly,
                (None, Some(_)) => Sync::LocalOnly,
                (None, None) => Sync::BadName,
            };
            Row {
                name: name.to_owned(),
                remote: r,
                local: l,
                sync,
            }
        })
        .collect();
    rows.sort_by(|a, b| (!a.is_dir(), &a.name).cmp(&(!b.is_dir(), &b.name)));
    rows
}

/// 원격 경로와 짝인 로컬 폴더를 읽는다 (파일은 MD5 까지). 루트에서는 링크가 `assets/` 의 같은 이름을 가린다.
fn scan_local(map: &Mapper, cwd: &RemotePath) -> Vec<LocalEntry> {
    let mut entries = scan_dir(&map.local(cwd));
    if cwd.is_root() {
        entries.retain(|e| map.link(&e.name).is_none());
        for (name, dir) in &map.links {
            if dir.is_dir() {
                entries.push(LocalEntry {
                    name: name.clone(),
                    is_dir: true,
                    size: 0,
                    md5: None,
                });
            }
        }
    }
    entries
}

/// 폴더 하나를 읽는다. 없으면 빈 목록.
fn scan_dir(dir: &Path) -> Vec<LocalEntry> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    read.flatten()
        .filter_map(|d| {
            let name = d.file_name().into_string().ok()?;
            if name.ends_with(PART_SUFFIX) {
                return None;
            }
            let meta = d.metadata().ok()?;
            let is_dir = meta.is_dir();
            let md5 = if is_dir {
                None
            } else {
                std::fs::read(d.path()).ok().map(|b| md5_hex(&b))
            };
            Some(LocalEntry {
                name,
                is_dir,
                size: if is_dir { 0 } else { meta.len() },
                md5,
            })
        })
        .collect()
}

/// 폴더 트리용 — 로컬 폴더의 하위 폴더 이름만 (MD5 를 읽지 않는다). 루트에서는 링크가 같은 이름을 가린다.
fn local_dirs(map: &Mapper, path: &RemotePath) -> Vec<String> {
    let mut dirs: Vec<String> = std::fs::read_dir(map.local(path))
        .map(|read| {
            read.flatten()
                .filter(|d| d.file_type().is_ok_and(|t| t.is_dir()))
                .filter_map(|d| d.file_name().into_string().ok())
                .collect()
        })
        .unwrap_or_default();
    if path.is_root() {
        dirs.retain(|name| map.link(name).is_none());
        dirs.extend(
            map.links
                .iter()
                .filter(|(_, dir)| dir.is_dir())
                .map(|(name, _)| name.clone()),
        );
    }
    dirs
}

/// RFC 3339 시각을 `2026-12-12 03:04` 로 줄인다 (UTC 그대로).
fn short_time(rfc3339: &str) -> String {
    rfc3339.get(..16).unwrap_or(rfc3339).replace('T', " ")
}

/// 확인을 기다리는 작업.
#[derive(Debug)]
struct Confirm {
    message: String,
    job: Job,
}

/// 사용자가 고른 작업 — 확인이 필요하면 물을 말이 붙는다.
type Pick = (Job, Option<String>);

/// 애셋 드라이브 — 화면 아래 패널(콘텐츠 브라우저와 같은 배치: 폴더 트리 · 파일 목록 · 상세).
#[derive(Debug)]
pub(crate) struct AssetDrive {
    open: bool,
    worker: Option<Worker>,
    /// 경로 대응 — 작업 스레드와 함께 본다.
    mapper: Arc<Mutex<Mapper>>,
    status: Status,
    root: String,
    cwd: RemotePath,
    remote: Option<Vec<Entry>>,
    local: Vec<LocalEntry>,
    /// 읽어 온 드라이브 폴더 목록 — 폴더 트리가 쓴다. 새로고침하면 비운다.
    listings: std::collections::HashMap<RemotePath, Vec<Entry>>,
    /// 트리를 펼쳐 읽어야 할 폴더 — 작업이 비면 하나씩 보낸다.
    want: Vec<RemotePath>,
    /// 지금 폴더에서 고른 항목 이름.
    selected: Option<String>,
    busy: Option<String>,
    progress: Option<(usize, usize)>,
    log: Vec<String>,
    confirm: Option<Confirm>,
    changed: bool,
    client_error: Option<String>,
}

impl Default for AssetDrive {
    fn default() -> Self {
        Self {
            open: false,
            worker: None,
            mapper: Arc::default(),
            status: Status::LoggedOut,
            root: DEFAULT_ROOT.to_owned(),
            cwd: RemotePath::root(),
            remote: None,
            local: Vec::new(),
            listings: std::collections::HashMap::new(),
            want: Vec::new(),
            selected: None,
            busy: None,
            progress: None,
            log: Vec::new(),
            confirm: None,
            changed: false,
            client_error: None,
        }
    }
}

const RED: egui::Color32 = egui::Color32::from_rgb(220, 100, 100);
const YELLOW: egui::Color32 = egui::Color32::from_rgb(230, 190, 80);

impl AssetDrive {
    /// 패널을 연다 (메뉴·스크립트 `drive`).
    pub(crate) fn open(&mut self) {
        self.open = true;
        self.reload_config();
        self.rescan_local();
    }

    /// 받은 파일이 있으면 한 번 참 — 콘텐츠 브라우저가 다시 읽는다.
    pub(crate) fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// `data/project.ron` 의 루트 이름·링크를 다시 읽는다. 루트 이름은 로그아웃 상태에서만 바꾼다.
    fn reload_config(&mut self) {
        let (root, mapper) = drive_config();
        if self.status == Status::LoggedOut {
            self.root = root;
        }
        if let Ok(mut m) = self.mapper.lock() {
            *m = mapper;
        }
    }

    fn map(&self) -> Mapper {
        self.mapper.lock().map(|m| m.clone()).unwrap_or_default()
    }

    fn rescan_local(&mut self) {
        self.local = scan_local(&self.map(), &self.cwd);
    }

    fn send(&mut self, job: Job, busy: &str) {
        let mapper = self.mapper.clone();
        let worker = self.worker.get_or_insert_with(|| Worker::spawn(mapper));
        if worker.jobs.send(job).is_ok() {
            self.busy = Some(busy.to_owned());
            self.progress = None;
        } else {
            self.note("작업 스레드가 멈췄습니다 — 에디터를 다시 여세요".into());
        }
    }

    fn note(&mut self, line: String) {
        self.log.push(line);
        if self.log.len() > 200 {
            self.log.remove(0);
        }
    }

    /// 매 프레임 — 패널이 숨겨져 있어도 작업 결과를 받는다.
    pub(crate) fn update(&mut self, ctx: &egui::Context) {
        self.poll();
        // 트리가 기다리는 폴더 목록 — 다른 작업이 없을 때 하나씩.
        if self.busy.is_none() && matches!(self.status, Status::Ready { .. }) {
            while let Some(path) = self.want.pop() {
                if !self.listings.contains_key(&path) {
                    self.send(Job::List(path), "폴더 읽는 중");
                    break;
                }
            }
        }
        if self.busy.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    fn poll(&mut self) {
        let Some(worker) = &self.worker else {
            return;
        };
        let replies: Vec<Reply> = worker.replies.try_iter().collect();
        for reply in replies {
            match reply {
                Reply::LoginUrl { url, opened } => {
                    self.status = Status::LoggingIn {
                        url: Some(url),
                        opened,
                    };
                }
                Reply::LoggedIn { account, root } => {
                    self.note(format!("로그인: {account} — 루트 '{root}'"));
                    self.status = Status::Ready { account, root };
                    self.cwd = RemotePath::root();
                    self.remote = None;
                    self.listings.clear();
                    self.selected = None;
                    self.rescan_local();
                }
                Reply::RootMissing(root) => {
                    self.busy = None;
                    self.status = Status::RootMissing(root);
                }
                Reply::Listing(path, entries) => {
                    if path == self.cwd {
                        self.remote = Some(entries.clone());
                        self.rescan_local();
                    }
                    self.listings.insert(path, entries);
                    self.busy = None;
                }
                Reply::Progress { label, done, total } => {
                    self.busy = Some(label);
                    self.progress = Some((done, total));
                }
                Reply::Finished {
                    message,
                    downloaded,
                } => {
                    self.note(message);
                    self.changed |= downloaded;
                    self.busy = None;
                    self.progress = None;
                    self.refresh();
                }
                Reply::Failed(e) => {
                    self.note(format!("오류 — {e}"));
                    self.busy = None;
                    self.progress = None;
                    if matches!(self.status, Status::LoggingIn { .. }) {
                        self.status = Status::LoggedOut;
                    }
                    self.rescan_local();
                }
                Reply::LoggedOut(message) => {
                    self.note(message);
                    self.status = Status::LoggedOut;
                    self.remote = None;
                    self.listings.clear();
                    self.want.clear();
                    self.selected = None;
                    self.busy = None;
                    self.cwd = RemotePath::root();
                }
            }
        }
    }

    /// 지금 폴더를 다시 읽는다. 트리가 읽어 둔 목록도 버린다 (올리기가 폴더를 만들었을 수 있다).
    fn refresh(&mut self) {
        if matches!(self.status, Status::Ready { .. }) {
            self.listings.clear();
            let cwd = self.cwd.clone();
            self.send(Job::List(cwd), "목록 읽는 중");
        }
        self.rescan_local();
    }

    fn go(&mut self, path: RemotePath) {
        if path == self.cwd {
            return;
        }
        self.cwd = path;
        self.selected = None;
        match self.listings.get(&self.cwd) {
            // 트리가 읽어 둔 폴더는 바로 보인다.
            Some(entries) => {
                self.remote = Some(entries.clone());
                self.rescan_local();
            }
            None => {
                self.remote = None;
                let cwd = self.cwd.clone();
                self.send(Job::List(cwd), "목록 읽는 중");
                self.rescan_local();
            }
        }
    }

    fn login(&mut self) {
        match load_client() {
            Ok(config) => {
                self.client_error = None;
                self.reload_config();
                self.status = Status::LoggingIn {
                    url: None,
                    opened: false,
                };
                let root = self.root.clone();
                self.send(
                    Job::Login { config, root },
                    "브라우저에서 로그인을 기다리는 중",
                );
            }
            Err(e) => self.client_error = Some(e),
        }
    }

    fn cancel(&mut self) {
        if let Some(w) = &self.worker {
            w.cancel.store(true, Ordering::Relaxed);
        }
    }

    fn label_of(&self, path: &RemotePath) -> String {
        if path.is_root() {
            self.root.clone()
        } else {
            path.to_string()
        }
    }

    /// 한 줄을 받는 작업 — 받을 수 없으면 `None`.
    fn down_job(&self, row: &Row) -> Option<Pick> {
        let ok = row.sync != Sync::BadName
            && row.sync != Sync::GoogleDoc
            && row.sync != Sync::Same
            && row.remote.is_some();
        let path = self.cwd.join(&row.name).ok().filter(|_| ok)?;
        let dir = row.is_dir();
        let ask = (dir || row.sync == Sync::Differs)
            .then(|| format!("{path} 를 받으면 로컬 파일을 덮어씁니다."));
        Some((Job::Download(vec![(path, dir)]), ask))
    }

    /// 한 줄을 올리는 작업 — 올릴 수 없으면 `None`.
    fn up_job(&self, row: &Row) -> Option<Pick> {
        let ok = row.sync != Sync::BadName && row.sync != Sync::Same && row.local.is_some();
        let path = self.cwd.join(&row.name).ok().filter(|_| ok)?;
        let dir = row.is_dir();
        let ask = (dir || row.sync == Sync::Differs)
            .then(|| format!("{path} 를 올리면 드라이브의 같은 이름 파일이 새 버전으로 바뀝니다."));
        Some((Job::Upload(vec![(path, dir)]), ask))
    }

    fn folder_down(&self) -> Pick {
        let here = self.cwd.clone();
        let label = self.label_of(&here);
        (
            Job::Download(vec![(here, true)]),
            Some(format!(
                "'{label}' 아래를 통째로 받습니다. 로컬의 같은 경로 파일은 덮어씁니다."
            )),
        )
    }

    fn folder_up(&self) -> Pick {
        let here = self.cwd.clone();
        let label = self.label_of(&here);
        (
            Job::Upload(vec![(here, true)]),
            Some(format!(
                "로컬 '{label}' 아래를 통째로 올립니다. 드라이브의 같은 이름 파일은 새 버전으로 바뀝니다."
            )),
        )
    }

    fn run(&mut self, pick: Pick) {
        match pick {
            (job, Some(message)) => self.confirm = Some(Confirm { message, job }),
            (job, None) => self.send(job, "작업 중"),
        }
    }

    /// 하단 패널을 그린다. 콘텐츠 브라우저 뒤에 부르면 그 위에 쌓인다.
    pub(crate) fn show(&mut self, ui: &mut egui::Ui) {
        if !self.open {
            return;
        }
        let ready = matches!(self.status, Status::Ready { .. });
        let rows = merge(self.remote.as_deref().unwrap_or(&[]), &self.local);
        let mut goto: Option<RemotePath> = None;
        let mut pick: Option<Pick> = None;
        egui::Panel::bottom("asset_drive")
            .resizable(true)
            .default_size(260.0)
            .min_size(140.0)
            .show(ui, |ui| {
                egui::Panel::top("asset_drive_toolbar").show(ui, |ui| {
                    self.toolbar(ui);
                    if ready {
                        self.address_bar(ui, &mut goto);
                    }
                    self.confirm_strip(ui);
                });
                egui::Panel::bottom("asset_drive_status").show(ui, |ui| {
                    self.status_line(ui, &rows);
                });
                if !ready {
                    egui::CentralPanel::default().show(ui, |ui| self.login_view(ui));
                    return;
                }
                egui::Panel::left("asset_drive_tree")
                    .resizable(true)
                    .default_size(200.0)
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("asset_drive_tree")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let map = self.map();
                                self.tree(ui, &map, &RemotePath::root(), &mut goto);
                            });
                    });
                egui::Panel::right("asset_drive_details")
                    .resizable(true)
                    .default_size(300.0)
                    .show(ui, |ui| {
                        if let Some(p) = self.details(ui, &rows) {
                            pick = Some(p);
                        }
                    });
                egui::CentralPanel::default().show(ui, |ui| {
                    if let Some(p) = self.list(ui, &rows, &mut goto) {
                        pick = Some(p);
                    }
                });
            });
        if let Some(p) = goto {
            self.go(p);
        }
        if let Some(p) = pick {
            self.run(p);
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        let busy = self.busy.is_some();
        ui.horizontal(|ui| {
            ui.strong("애셋 드라이브");
            match &self.status {
                Status::Ready { account, root } => {
                    ui.weak(format!("· {account} · 루트 '{root}'"));
                }
                Status::LoggingIn { .. } => {
                    ui.weak("· 로그인 중");
                }
                Status::RootMissing(root) => {
                    ui.weak(format!("· 루트 '{root}' 없음"));
                }
                Status::LoggedOut => {
                    ui.weak("· 로그인되어 있지 않음");
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("×").on_hover_text("패널 닫기").clicked() {
                    self.open = false;
                }
                let logged_in =
                    matches!(self.status, Status::Ready { .. } | Status::RootMissing(_));
                if logged_in
                    && ui
                        .add_enabled(!busy, egui::Button::new("로그아웃"))
                        .clicked()
                {
                    self.send(Job::Logout, "로그아웃 중");
                }
                if matches!(self.status, Status::Ready { .. })
                    && ui
                        .add_enabled(!busy, egui::Button::new("⟳ 새로고침"))
                        .clicked()
                {
                    self.refresh();
                }
            });
        });
    }

    /// 경로 막대 — ⬆ · 루트 / 폴더 / … · 짝인 로컬 경로.
    fn address_bar(&self, ui: &mut egui::Ui, goto: &mut Option<RemotePath>) {
        let busy = self.busy.is_some();
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!busy && !self.cwd.is_root(), egui::Button::new("⬆"))
                .on_hover_text("위 폴더")
                .clicked()
            {
                *goto = Some(self.cwd.parent());
            }
            if ui
                .add_enabled(!busy, egui::Button::new(self.root.as_str()).small())
                .clicked()
            {
                *goto = Some(RemotePath::root());
            }
            let parts = self.cwd.parts();
            for i in 0..parts.len() {
                ui.label("›");
                if ui
                    .add_enabled(!busy, egui::Button::new(parts[i].as_str()).small())
                    .clicked()
                    && let Ok(p) = RemotePath::new(parts[..=i].iter().cloned())
                {
                    *goto = Some(p);
                }
            }
            ui.weak(format!("  ↔  {}", self.map().local(&self.cwd).display()));
        });
    }

    fn confirm_strip(&mut self, ui: &mut egui::Ui) {
        let Some(c) = &self.confirm else {
            return;
        };
        let message = c.message.clone();
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(YELLOW, message);
            if ui.button("계속").clicked()
                && let Some(c) = self.confirm.take()
            {
                self.send(c.job, "작업 중");
            }
            if ui.button("그만두기").clicked() {
                self.confirm = None;
            }
        });
    }

    /// 아래 줄 — 작업 중이면 진행, 아니면 개수·상태별 합계.
    fn status_line(&mut self, ui: &mut egui::Ui, rows: &[Row]) {
        ui.horizontal(|ui| {
            if let Some(busy) = self.busy.clone() {
                ui.spinner();
                if let Some((done, total)) = self.progress
                    && total > 0
                {
                    #[allow(clippy::cast_precision_loss)]
                    let f = done as f32 / total as f32;
                    ui.add(
                        egui::ProgressBar::new(f)
                            .desired_width(140.0)
                            .text(format!("{done}/{total}")),
                    );
                }
                ui.label(busy);
                if ui.small_button("취소").clicked() {
                    self.cancel();
                }
                return;
            }
            if matches!(self.status, Status::Ready { .. }) {
                ui.weak(format!("{}개 항목", rows.len()));
                for sync in [Sync::Differs, Sync::RemoteOnly, Sync::LocalOnly] {
                    let n = rows.iter().filter(|r| r.sync == sync).count();
                    if n > 0 {
                        ui.label(
                            egui::RichText::new(format!("· {} {n}", sync.label()))
                                .color(sync.color())
                                .small(),
                        );
                    }
                }
                if let Some(name) = &self.selected {
                    ui.weak(format!("· 선택: {name}"));
                }
            }
            if let Some(last) = self.log.last() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.weak(last);
                });
            }
        });
    }

    /// 로그인 전 — 로그인 단추·진행·루트 만들기.
    fn login_view(&mut self, ui: &mut egui::Ui) {
        let busy = self.busy.is_some();
        ui.add_space(8.0);
        match self.status.clone() {
            Status::LoggedOut => {
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new("구글 계정으로 로그인").min_size([180.0, 28.0].into()),
                    )
                    .clicked()
                {
                    self.login();
                }
                if let Some(e) = &self.client_error {
                    ui.colored_label(RED, e);
                }
            }
            Status::LoggingIn { url, opened } => {
                ui.label("브라우저에서 구글 계정을 고르고 권한을 허용하세요. (최대 5분)");
                if let Some(url) = url {
                    ui.horizontal(|ui| {
                        if !opened {
                            ui.colored_label(YELLOW, "브라우저를 열지 못했습니다 —");
                        }
                        if ui.button("로그인 주소 복사").clicked() {
                            ui.ctx().copy_text(url.clone());
                        }
                        if ui.button("브라우저 다시 열기").clicked() {
                            let _ = Session::open_browser(&url);
                        }
                    });
                }
            }
            Status::RootMissing(root) => {
                ui.label(format!(
                    "드라이브에 '{root}' 폴더가 없습니다 (이 계정이 볼 수 있는 곳에)."
                ));
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(format!("내 드라이브에 '{root}' 만들기")),
                    )
                    .clicked()
                {
                    self.send(Job::CreateRoot, "폴더 만드는 중");
                }
            }
            Status::Ready { .. } => {}
        }
        ui.add_space(6.0);
        ui.weak(format!(
            "드라이브의 '{}' 폴더 ↔ 프로젝트의 {LOCAL_ROOT}/ 폴더. 로그인 정보는 저장하지 않습니다 — 에디터를 켤 때마다 로그인합니다.",
            self.root
        ));
        self.log_view(ui);
    }

    /// 왼쪽 — 폴더 트리. 드라이브 폴더와 로컬 폴더를 합쳐 보인다. 펼친 폴더는 그때 읽는다.
    fn tree(
        &mut self,
        ui: &mut egui::Ui,
        map: &Mapper,
        path: &RemotePath,
        goto: &mut Option<RemotePath>,
    ) {
        let name = if path.is_root() {
            self.root.clone()
        } else {
            path.name().unwrap_or_default().to_owned()
        };
        let picked = *path == self.cwd;
        let id = ui.make_persistent_id(("asset_drive_tree", path.to_string()));
        let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
            ui.ctx(),
            id,
            path.is_root(),
        );
        // 지금 폴더의 조상은 펼친다 — 목록에서 들어가도 트리가 따라온다.
        let ancestor = self.cwd.parts().starts_with(path.parts()) && !picked;
        if ancestor {
            state.set_open(true);
        }
        let open = state.is_open();
        let mut kids: Vec<String> = Vec::new();
        let remote = self.listings.get(path);
        if let Some(entries) = remote {
            kids.extend(
                entries
                    .iter()
                    .filter(|e| e.kind == EntryKind::Folder && e.usable)
                    .map(|e| e.name.clone()),
            );
        }
        kids.extend(local_dirs(map, path));
        kids.sort_unstable();
        kids.dedup();
        if open && remote.is_none() && !self.want.contains(path) {
            self.want.push(path.clone());
        }
        let label = |ui: &mut egui::Ui, goto: &mut Option<RemotePath>| {
            let text = format!("📁 {name}");
            if ui.selectable_label(picked, text).clicked() {
                *goto = Some(path.clone());
            }
        };
        // 읽기 전에는 하위가 있는지 모른다 — 펼칠 수 있게 둔다.
        if kids.is_empty() && remote.is_some() {
            ui.horizontal(|ui| {
                ui.add_space(ui.spacing().indent);
                label(ui, goto);
            });
            return;
        }
        state.show_header(ui, |ui| label(ui, goto)).body(|ui| {
            if kids.is_empty() {
                ui.weak("읽는 중…");
            }
            for kid in &kids {
                if let Ok(p) = path.join(kid) {
                    self.tree(ui, map, &p, goto);
                }
            }
        });
    }

    /// 가운데 — 지금 폴더의 파일 목록. 누르면 고르고, 폴더는 두 번 눌러 들어간다. 오른쪽 클릭은 메뉴.
    fn list(
        &mut self,
        ui: &mut egui::Ui,
        rows: &[Row],
        goto: &mut Option<RemotePath>,
    ) -> Option<Pick> {
        let busy = self.busy.is_some();
        let mut pick = None;
        if self.remote.is_none() {
            ui.weak("드라이브 목록을 읽는 중…");
        }
        egui::ScrollArea::both()
            .id_salt("asset_drive_rows")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Grid::new("asset_drive_grid")
                    .striped(true)
                    .num_columns(5)
                    .spacing([16.0, 4.0])
                    .min_col_width(60.0)
                    .show(ui, |ui| {
                        ui.strong("이름");
                        ui.strong("상태");
                        ui.strong("드라이브");
                        ui.strong("로컬");
                        ui.strong("수정 (드라이브, UTC)");
                        ui.end_row();
                        for row in rows {
                            let dir = row.is_dir();
                            let icon = if dir {
                                "📁"
                            } else if row.sync == Sync::GoogleDoc {
                                "📝"
                            } else {
                                "📄"
                            };
                            let picked = self.selected.as_deref() == Some(row.name.as_str());
                            let r = ui.selectable_label(picked, format!("{icon} {}", row.name));
                            if r.clicked() {
                                self.selected = Some(row.name.clone());
                            }
                            let enter = dir && row.sync != Sync::BadName;
                            if r.double_clicked()
                                && enter
                                && !busy
                                && let Ok(p) = self.cwd.join(&row.name)
                            {
                                *goto = Some(p);
                            }
                            let can_down = self.down_job(row).is_some();
                            let can_up = self.up_job(row).is_some();
                            let _ = r.context_menu(|ui| {
                                self.selected = Some(row.name.clone());
                                if enter
                                    && ui.add_enabled(!busy, egui::Button::new("열기")).clicked()
                                    && let Ok(p) = self.cwd.join(&row.name)
                                {
                                    *goto = Some(p);
                                    ui.close();
                                }
                                if ui
                                    .add_enabled(!busy && can_down, egui::Button::new("⬇ 받기"))
                                    .clicked()
                                {
                                    pick = self.down_job(row);
                                    ui.close();
                                }
                                if ui
                                    .add_enabled(!busy && can_up, egui::Button::new("⬆ 올리기"))
                                    .clicked()
                                {
                                    pick = self.up_job(row);
                                    ui.close();
                                }
                            });
                            let mut status = format!("● {}", row.sync.label());
                            if row.remote.as_ref().is_some_and(|e| e.duplicate) {
                                status.push_str(" · 같은 이름 여럿");
                            }
                            ui.label(egui::RichText::new(status).color(row.sync.color()));
                            ui.label(match &row.remote {
                                Some(e) if e.kind == EntryKind::Folder => "폴더".to_owned(),
                                Some(e) => e.size.map_or_else(|| "—".to_owned(), human_size),
                                None => String::new(),
                            });
                            ui.label(match &row.local {
                                Some(l) if l.is_dir => "폴더".to_owned(),
                                Some(l) => human_size(l.size),
                                None => String::new(),
                            });
                            ui.weak(
                                row.remote
                                    .as_ref()
                                    .and_then(|e| e.modified.as_deref())
                                    .map(short_time)
                                    .unwrap_or_default(),
                            );
                            ui.end_row();
                        }
                    });
                if rows.is_empty() && self.remote.is_some() {
                    ui.weak("비어 있습니다.");
                }
            });
        pick
    }

    /// 오른쪽 — 고른 항목(없으면 지금 폴더)의 자세한 정보와 받기·올리기, 그 아래 기록.
    fn details(&mut self, ui: &mut egui::Ui, rows: &[Row]) -> Option<Pick> {
        let busy = self.busy.is_some();
        let mut pick = None;
        let row = self
            .selected
            .as_deref()
            .and_then(|name| rows.iter().find(|r| r.name == name));
        match row {
            Some(row) => {
                ui.strong(&row.name);
                ui.label(egui::RichText::new(row.sync.label()).color(row.sync.color()));
                egui::Grid::new("asset_drive_detail")
                    .num_columns(2)
                    .spacing([10.0, 2.0])
                    .show(ui, |ui| {
                        if let Ok(p) = self.cwd.join(&row.name) {
                            ui.weak("드라이브");
                            ui.label(format!(
                                "{}/{}",
                                self.root,
                                p.to_string().trim_start_matches('/')
                            ));
                            ui.end_row();
                            ui.weak("로컬");
                            ui.label(self.map().local(&p).display().to_string());
                            ui.end_row();
                        }
                        if let Some(e) = &row.remote {
                            if let Some(size) = e.size {
                                ui.weak("드라이브 크기");
                                ui.label(human_size(size));
                                ui.end_row();
                            }
                            if let Some(m) = &e.modified {
                                ui.weak("수정 (UTC)");
                                ui.label(short_time(m));
                                ui.end_row();
                            }
                            if let Some(md5) = &e.md5 {
                                ui.weak("드라이브 MD5");
                                ui.monospace(md5);
                                ui.end_row();
                            }
                        }
                        if let Some(l) = &row.local
                            && !l.is_dir
                        {
                            ui.weak("로컬 크기");
                            ui.label(human_size(l.size));
                            ui.end_row();
                            if let Some(md5) = &l.md5 {
                                ui.weak("로컬 MD5");
                                ui.monospace(md5);
                                ui.end_row();
                            }
                        }
                    });
                let can_down = self.down_job(row).is_some();
                let can_up = self.up_job(row).is_some();
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!busy && can_down, egui::Button::new("⬇ 받기"))
                        .clicked()
                    {
                        pick = self.down_job(row);
                    }
                    if ui
                        .add_enabled(!busy && can_up, egui::Button::new("⬆ 올리기"))
                        .clicked()
                    {
                        pick = self.up_job(row);
                    }
                });
            }
            None => {
                ui.strong(format!("📁 {}", self.label_of(&self.cwd)));
                ui.weak(format!("↔ {}", self.map().local(&self.cwd).display()));
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!busy, egui::Button::new("⬇ 폴더 전체 받기"))
                        .clicked()
                    {
                        pick = Some(self.folder_down());
                    }
                    if ui
                        .add_enabled(!busy, egui::Button::new("⬆ 폴더 전체 올리기"))
                        .clicked()
                    {
                        pick = Some(self.folder_up());
                    }
                });
                ui.weak("항목을 누르면 자세히 보입니다. 폴더는 두 번 눌러 들어갑니다.");
            }
        }
        self.log_view(ui);
        pick
    }

    fn log_view(&self, ui: &mut egui::Ui) {
        if self.log.is_empty() {
            return;
        }
        ui.separator();
        ui.weak("기록");
        egui::ScrollArea::vertical()
            .id_salt("asset_drive_log")
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show(ui, |ui| {
                for line in &self.log {
                    ui.small(line);
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn remote(name: &str, kind: EntryKind, md5: Option<&str>) -> Entry {
        Entry {
            name: name.into(),
            kind,
            size: Some(3),
            modified: None,
            md5: md5.map(str::to_owned),
            usable: check_name(name).is_ok(),
            duplicate: false,
        }
    }

    fn local(name: &str, is_dir: bool, md5: Option<&str>) -> LocalEntry {
        LocalEntry {
            name: name.into(),
            is_dir,
            size: 3,
            md5: md5.map(str::to_owned),
        }
    }

    #[test]
    fn rows_compare_by_md5_and_put_folders_first() {
        let rows = merge(
            &[
                remote("a.png", EntryKind::File, Some("x")),
                remote("b.png", EntryKind::File, Some("y")),
                remote("c.png", EntryKind::File, None),
                remote("docs", EntryKind::GoogleDoc, None),
                remote("sprites", EntryKind::Folder, None),
                remote("a/b", EntryKind::File, None),
            ],
            &[
                local("a.png", false, Some("x")),
                local("b.png", false, Some("z")),
                local("mine.png", false, Some("m")),
                local("zz", true, None),
            ],
        );
        let get = |n: &str| rows.iter().find(|r| r.name == n).unwrap().sync;
        assert_eq!(get("a.png"), Sync::Same);
        assert_eq!(get("b.png"), Sync::Differs);
        assert_eq!(get("c.png"), Sync::RemoteOnly);
        assert_eq!(get("docs"), Sync::GoogleDoc);
        assert_eq!(get("mine.png"), Sync::LocalOnly);
        assert_eq!(get("a/b"), Sync::BadName);
        assert_eq!(rows[0].name, "sprites");
        assert_eq!(rows[1].name, "zz");
    }

    #[test]
    fn links_send_one_root_folder_elsewhere() {
        let map = Mapper::new(
            PathBuf::from("assets"),
            [
                ("sprites".to_owned(), "../canvas/sprites".to_owned()),
                ("../bad".to_owned(), "x".to_owned()),
            ],
        );
        let p = RemotePath::parse("sprites/iso/slime.canvas").unwrap();
        assert_eq!(
            map.local(&p),
            Path::new("../canvas/sprites")
                .join("iso")
                .join("slime.canvas")
        );
        let q = RemotePath::parse("tiles/grass.png").unwrap();
        assert_eq!(
            map.local(&q),
            Path::new("assets").join("tiles").join("grass.png")
        );
        assert_eq!(map.links.len(), 1, "쓸 수 없는 링크 이름은 버린다");
        assert!(RemotePath::parse("sprites/../../etc").is_err());
    }

    #[test]
    fn local_walk_skips_partials_and_follows_links() {
        let dir = std::env::temp_dir().join(format!("nexus-drive-walk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let assets = dir.join("assets");
        let canvas = dir.join("canvas");
        std::fs::create_dir_all(assets.join("sub")).unwrap();
        std::fs::create_dir_all(assets.join("sprites")).unwrap();
        std::fs::create_dir_all(&canvas).unwrap();
        std::fs::write(assets.join("a.png"), b"a").unwrap();
        std::fs::write(assets.join("sub").join("b.png"), b"b").unwrap();
        std::fs::write(assets.join("c.png.drive-part"), b"c").unwrap();
        // 링크에 가려진 assets/sprites 는 쓰지 않는다.
        std::fs::write(assets.join("sprites").join("hidden.png"), b"h").unwrap();
        std::fs::write(canvas.join("hero.canvas"), b"x").unwrap();
        let map = Mapper::new(
            assets,
            [("sprites".to_owned(), canvas.to_string_lossy().into_owned())],
        );
        let mut out = Vec::new();
        collect_local(&map, &RemotePath::root(), &mut out).unwrap();
        let names: Vec<String> = out.iter().map(ToString::to_string).collect();
        assert_eq!(names, ["/a.png", "/sprites/hero.canvas", "/sub/b.png"]);
        let root = scan_local(&map, &RemotePath::root());
        assert!(root.iter().any(|e| e.name == "sprites" && e.is_dir));
        assert_eq!(root.iter().filter(|e| e.name == "sprites").count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
