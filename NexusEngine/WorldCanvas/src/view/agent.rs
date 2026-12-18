//! 에이전트 연동 — 프롬프트를 외부 에이전트 CLI 에 넘기고 진행 상황을 대화 내역으로 받는다.
//!
//! 에이전트는 WorldCanvas 폴더를 작업 폴더로 삼아 원본(.canvas 등)과 `worldcanvas` CLI 를 직접 다룬다.
//! 결과물은 파일로 남고, 뷰어의 파일 감시가 그것을 다시 읽어 보여 준다 — 그래서 GUI 없이
//! 에이전트가 직접 작업하는 기존 방식과 같은 경로를 쓴다.
//!
//! | 백엔드 | 실행 | 이어가기 |
//! |---|---|---|
//! | Claude | `claude -p --output-format stream-json --verbose [--resume id]` (프롬프트는 stdin) | 세션 id |
//! | Antigravity | `agy -p <프롬프트> --output-format stream-json [--conversation id]` (Antigravity CLI 헤드리스) | conversation_id |
//! | 사용자 명령 | `WORLDCANVAS_AGENT_CMD` (Gemini CLI 등). 프롬프트는 stdin, 출력은 줄 단위 텍스트 | 없음 |
//!
//! Antigravity CLI 는 저장된 로그인 정보를 쓴다 — 처음 한 번 터미널에서 `agy` 를 실행해 로그인해 둔다.
//! 헤드리스에서는 확인 창이 없어서, 허용되지 않은 동작은 거절된 채 계속 진행한다 (stderr 에 알림).
//!
//! 환경 변수:
//! - `WORLDCANVAS_CLAUDE_ARGS` — Claude 에 덧붙일 인수 (기본: 편집 허용 + worldcanvas·cargo 실행 허용)
//! - `WORLDCANVAS_AGY` — `agy` 실행 파일 경로 (기본: PATH 에서 찾기)
//! - `WORLDCANVAS_AGY_ARGS` — Antigravity 에 덧붙일 인수 (기본: `--mode accept-edits`).
//!   명령 실행까지 묻지 않고 허용하려면 `~/.gemini/antigravity-cli/settings.json` 의 `permissions.allow` 에
//!   `"command(cargo)"` 같은 규칙을 넣는다
//! - `WORLDCANVAS_AGENT_CMD` / `WORLDCANVAS_AGENT_NAME` — 사용자 명령 백엔드와 그 표시 이름

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};

use serde_json::Value;

/// Claude 기본 권한 — 파일 편집과 이 도구의 빌드·확인 명령만 묻지 않고 허용한다.
/// Antigravity 기본 — 파일 편집은 묻지 않고 허용, 명령은 사용자 설정(permissions.allow)을 따른다.
const AGY_DEFAULT_ARGS: &[&str] = &["--mode", "accept-edits"];

const CLAUDE_DEFAULT_ARGS: &[&str] = &[
    "--permission-mode",
    "acceptEdits",
    "--allowedTools",
    "Bash(cargo run:*)",
    "Bash(cargo build:*)",
    "Bash(worldcanvas:*)",
    "Bash(python:*)",
    "Bash(blender:*)",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Backend {
    Claude,
    /// Antigravity CLI (`agy`) 헤드리스 모드.
    Antigravity,
    /// 사용자 지정 명령 (`WORLDCANVAS_AGENT_CMD`). 이름은 표시용.
    Command {
        name: String,
        cmd: String,
    },
}

impl Backend {
    /// 쓸 수 있는 백엔드 목록. Claude·Antigravity 는 항상 (없으면 보낼 때 안내), 사용자 명령은 환경 변수가 있을 때.
    pub fn available() -> Vec<Self> {
        let mut v = vec![Self::Claude, Self::Antigravity];
        if let Ok(cmd) = std::env::var("WORLDCANVAS_AGENT_CMD")
            && !cmd.trim().is_empty()
        {
            let name =
                std::env::var("WORLDCANVAS_AGENT_NAME").unwrap_or_else(|_| "사용자 명령".into());
            v.push(Self::Command { name, cmd });
        }
        v
    }

    pub fn label(&self) -> &str {
        match self {
            Self::Claude => "Claude",
            Self::Antigravity => "Antigravity",
            Self::Command { name, .. } => name,
        }
    }

    /// 세션을 이어갈 수 있는가 (다음 프롬프트에 id 를 넘긴다).
    pub fn resumes(&self) -> bool {
        matches!(self, Self::Claude | Self::Antigravity)
    }

    fn format(&self) -> Format {
        match self {
            Self::Claude => Format::Claude,
            Self::Antigravity => Format::Agy,
            Self::Command { .. } => Format::Text,
        }
    }
}

/// 에이전트 출력 형식.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    Text,
    Claude,
    Agy,
}

/// PATH 에서 실행 파일을 찾는다. Windows 는 npm 이 까는 `.cmd` 도 본다.
fn which(name: &str) -> Option<PathBuf> {
    let exts: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd", ".bat", ""]
    } else {
        &[""]
    };
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths).find_map(|dir| {
        exts.iter()
            .map(|e| dir.join(format!("{name}{e}")))
            .find(|p| p.is_file())
    })
}

/// 대화 내역 한 줄.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Role {
    User,
    Agent,
    /// 도구 호출 (편집·명령 실행) — 흐리게 표시.
    Tool,
    /// 상태·오류.
    System,
}

impl Role {
    pub fn tag(&self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Agent => "agent",
            Self::Tool => "tool",
            Self::System => "system",
        }
    }

    pub fn from_tag(s: &str) -> Self {
        match s {
            "user" => Self::User,
            "agent" => Self::Agent,
            "tool" => Self::Tool,
            _ => Self::System,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub role: Role,
    pub text: String,
}

/// 실행 중인 에이전트가 보내는 소식.
#[derive(Debug)]
pub enum Event {
    Entry(Entry),
    /// Claude 세션 id — 다음 프롬프트에서 `--resume` 으로 이어간다.
    Session(String),
    /// 끝났다 (성공 여부).
    Done(bool),
}

/// 실행 중인 작업 하나.
#[derive(Debug)]
pub struct Run {
    child: Child,
    pub rx: Receiver<Event>,
}

impl Run {
    pub fn stop(&mut self) {
        let _ = self.child.kill();
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

/// 에이전트에게 프롬프트를 보낸다. `session` 이 있으면 이어서 대화한다 (Claude).
pub fn start(
    backend: &Backend,
    workdir: &Path,
    prompt: &str,
    session: Option<&str>,
) -> Result<Run, String> {
    let mut cmd = match backend {
        Backend::Claude => {
            let mut c = Command::new("claude");
            c.args(["-p", "--output-format", "stream-json", "--verbose"]);
            match std::env::var("WORLDCANVAS_CLAUDE_ARGS") {
                Ok(extra) => {
                    c.args(extra.split_whitespace());
                }
                Err(_) => {
                    c.args(CLAUDE_DEFAULT_ARGS);
                }
            }
            if let Some(id) = session {
                c.args(["--resume", id]);
            }
            c
        }
        Backend::Antigravity => {
            let exe = std::env::var("WORLDCANVAS_AGY")
                .map(PathBuf::from)
                .ok()
                .or_else(|| which("agy"))
                .ok_or(
                    "Antigravity CLI(agy)를 찾지 못함 — 설치한 뒤 터미널에서 `agy` 를 한 번 실행해 \
                     로그인하거나, WORLDCANVAS_AGY 로 경로를 지정",
                )?;
            let mut c = Command::new(exe);
            // agy 는 stdin 프롬프트가 문서화되어 있지 않아 -p 인수로 넘긴다.
            c.arg("-p")
                .arg(with_context(prompt, session.is_none()))
                .args(["--output-format", "stream-json"]);
            match std::env::var("WORLDCANVAS_AGY_ARGS") {
                Ok(extra) => {
                    c.args(extra.split_whitespace());
                }
                Err(_) => {
                    c.args(AGY_DEFAULT_ARGS);
                }
            }
            if let Some(id) = session {
                c.args(["--conversation", id]);
            }
            c
        }
        Backend::Command { cmd, .. } => shell(cmd),
    };
    let stdin_prompt = !matches!(backend, Backend::Antigravity);
    let mut child = cmd
        .current_dir(workdir)
        .stdin(if stdin_prompt {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{} 실행 실패: {e}", backend.label()))?;

    // 프롬프트는 stdin 으로 — 따옴표·줄바꿈 이스케이프 문제가 없다.
    if stdin_prompt && let Some(mut stdin) = child.stdin.take() {
        let text = with_context(prompt, session.is_none());
        stdin
            .write_all(text.as_bytes())
            .map_err(|e| format!("프롬프트 전달 실패: {e}"))?;
    }
    let (tx, rx) = channel();
    let stdout = child.stdout.take().ok_or("stdout 없음")?;
    let stderr = child.stderr.take().ok_or("stderr 없음")?;
    let format = backend.format();
    {
        let tx = tx.clone();
        std::thread::spawn(move || read_stdout(stdout, format, &tx));
    }
    std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if !line.trim().is_empty() {
                let _ = tx.send(Event::Entry(Entry {
                    role: Role::System,
                    text: line,
                }));
            }
        }
    });
    Ok(Run { child, rx })
}

/// 첫 프롬프트에는 이 도구가 무엇인지 짧게 알려 준다 — 결과가 뷰어에 보이도록 파일로 남기라고.
fn with_context(prompt: &str, first: bool) -> String {
    if !first {
        return prompt.to_owned();
    }
    format!(
        "[WorldCanvas 뷰어에서 보낸 요청]\n\
         작업 폴더는 WorldCanvas 다. 결과는 파일로 남겨라 — 뷰어가 sprites/ 의 .canvas 와 \
         models/ 의 .glb·.gltf·.model.ron 을 감시해 바로 보여 준다.\n\
         - 도트(2D) 작업은 ART_GUIDE.md 를 따른다.\n\
         - 3D 작업은 MODEL_GUIDE.md 를 따른다: 도형 조합이면 models/<이름>.model.ron 을 쓰고 \
         (뷰어가 바로 다시 그린다), 유기적인 형태·부드러운 가중치가 필요하면 블렌더 스크립트를 쓰고 \
         `cargo run --bin worldcanvas -- blender <스크립트> -o models/<이름>.glb` 로 내보낸다.\n\n{prompt}"
    )
}

/// Windows — `cmd /S /C "…"` 로 명령 줄을 그대로 넘긴다. 일반 인수로 넘기면 따옴표가 `\"` 로 바뀌어
/// `cmd` 가 경로의 따옴표를 알아보지 못한다.
#[cfg(windows)]
pub fn shell(cmd: &str) -> Command {
    use std::os::windows::process::CommandExt;
    let mut c = Command::new("cmd");
    c.args(["/S", "/C"]).raw_arg(format!("\"{cmd}\""));
    c
}

#[cfg(not(windows))]
pub fn shell(cmd: &str) -> Command {
    let mut c = Command::new("sh");
    c.args(["-c", cmd]);
    c
}

fn read_stdout(stdout: impl std::io::Read, format: Format, tx: &Sender<Event>) {
    let mut ok = true;
    let mut saw_result = false;
    let mut agy = AgyParser::default();
    for line in BufReader::new(stdout).lines().map_while(Result::ok) {
        if format == Format::Text {
            if !line.trim().is_empty() {
                let _ = tx.send(Event::Entry(Entry {
                    role: Role::Agent,
                    text: line,
                }));
            }
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let events = match format {
            Format::Claude => parse_claude(&v),
            _ => agy.parse(&v),
        };
        for ev in events {
            if let Event::Done(s) = ev {
                ok = s;
                saw_result = true;
            } else {
                let _ = tx.send(ev);
            }
        }
    }
    let _ = tx.send(Event::Done(ok && (saw_result || format == Format::Text)));
}

/// Antigravity CLI stream-json — `init` → `step_update`… → `result`.
/// 답변 글은 같은 step_index 의 `text_delta` 조각을 모아 `DONE` 에서 한 줄로 낸다.
#[derive(Debug, Default)]
struct AgyParser {
    texts: std::collections::HashMap<u64, String>,
}

impl AgyParser {
    fn parse(&mut self, v: &Value) -> Vec<Event> {
        let mut out = Vec::new();
        match v.get("event").and_then(Value::as_str) {
            Some("init") => {
                if let Some(id) = v.get("conversation_id").and_then(Value::as_str) {
                    out.push(Event::Session(id.to_owned()));
                }
            }
            Some("step_update") => {
                let Some(st) = v.get("step_update") else {
                    return out;
                };
                let s = |k: &str| st.get(k).and_then(Value::as_str);
                let index = st.get("step_index").and_then(Value::as_u64).unwrap_or(0);
                let done = s("state") == Some("DONE");
                match s("step_type") {
                    Some("agent_response") => {
                        let buf = self.texts.entry(index).or_default();
                        if let Some(d) = s("text_delta") {
                            buf.push_str(d);
                        }
                        if done {
                            let text = self.texts.remove(&index).unwrap_or_default();
                            if !text.trim().is_empty() {
                                out.push(Event::Entry(Entry {
                                    role: Role::Agent,
                                    text: text.trim().to_owned(),
                                }));
                            }
                        }
                    }
                    Some("tool") if done => {
                        let info = st.get("tool_info");
                        let name = s("tool_name")
                            .or_else(|| info.and_then(|i| i.get("name")).and_then(Value::as_str))
                            .unwrap_or("?");
                        out.push(Event::Entry(Entry {
                            role: Role::Tool,
                            text: format!(
                                "{name} {}",
                                tool_summary(info.and_then(|i| i.get("parameters")))
                            ),
                        }));
                        if let Some(msg) = info
                            .and_then(|i| i.pointer("/error/message"))
                            .and_then(Value::as_str)
                        {
                            out.push(Event::Entry(Entry {
                                role: Role::System,
                                text: format!("{name} 실패: {msg}"),
                            }));
                        }
                    }
                    _ => {}
                }
            }
            Some("result") => {
                let r = v.get("result").unwrap_or(&Value::Null);
                if let Some(id) = r.get("conversation_id").and_then(Value::as_str) {
                    out.push(Event::Session(id.to_owned()));
                }
                let status = r.get("status").and_then(Value::as_str).unwrap_or("");
                let ok = status == "SUCCESS";
                if !ok {
                    let msg = r
                        .get("error")
                        .and_then(Value::as_str)
                        .map_or_else(|| format!("Antigravity 상태: {status}"), str::to_owned);
                    out.push(Event::Entry(Entry {
                        role: Role::System,
                        text: msg,
                    }));
                }
                out.push(Event::Done(ok));
            }
            _ => {}
        }
        out
    }
}

/// Claude stream-json 한 줄을 소식으로 바꾼다.
fn parse_claude(v: &Value) -> Vec<Event> {
    let mut out = Vec::new();
    let str_of = |k: &str| v.get(k).and_then(Value::as_str);
    match str_of("type") {
        Some("system") if str_of("subtype") == Some("init") => {
            if let Some(id) = str_of("session_id") {
                out.push(Event::Session(id.to_owned()));
            }
        }
        Some("assistant") => {
            let content = v.pointer("/message/content").and_then(Value::as_array);
            for block in content.into_iter().flatten() {
                match block.get("type").and_then(Value::as_str) {
                    Some("text") => {
                        if let Some(t) = block.get("text").and_then(Value::as_str)
                            && !t.trim().is_empty()
                        {
                            out.push(Event::Entry(Entry {
                                role: Role::Agent,
                                text: t.trim().to_owned(),
                            }));
                        }
                    }
                    Some("tool_use") => {
                        let name = block.get("name").and_then(Value::as_str).unwrap_or("?");
                        out.push(Event::Entry(Entry {
                            role: Role::Tool,
                            text: format!("{name} {}", tool_summary(block.get("input"))),
                        }));
                    }
                    _ => {}
                }
            }
        }
        Some("result") => {
            if let Some(id) = str_of("session_id") {
                out.push(Event::Session(id.to_owned()));
            }
            let is_error = v.get("is_error").and_then(Value::as_bool).unwrap_or(false);
            if is_error {
                let msg = str_of("result").unwrap_or("에이전트 오류");
                out.push(Event::Entry(Entry {
                    role: Role::System,
                    text: msg.to_owned(),
                }));
            }
            out.push(Event::Done(!is_error));
        }
        _ => {}
    }
    out
}

/// 도구 입력에서 사람이 읽을 한 줄 — 파일 경로나 명령.
fn tool_summary(input: Option<&Value>) -> String {
    let Some(input) = input else {
        return String::new();
    };
    // Claude: file_path·command… / Antigravity: CommandLine·TargetFile… (대소문자 그대로 둘 다 본다)
    for key in [
        "file_path",
        "command",
        "pattern",
        "path",
        "description",
        "CommandLine",
        "TargetFile",
        "AbsolutePath",
        "Query",
    ] {
        if let Some(s) = input.get(key).and_then(Value::as_str) {
            let s: String = s.lines().next().unwrap_or("").chars().take(120).collect();
            return s;
        }
    }
    String::new()
}

// ---------------------------------------------------------------- 대화 내역 저장

/// 대화 내역 파일 — `<작업 폴더>/.session/<백엔드>.jsonl`. 첫 줄에 세션 id 를 둘 수 있다.
pub fn history_path(workdir: &Path, backend: &Backend) -> PathBuf {
    let name: String = backend
        .label()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect();
    workdir.join(".session").join(format!("{name}.jsonl"))
}

pub fn load_history(path: &Path) -> (Vec<Entry>, Option<String>) {
    let Ok(text) = std::fs::read_to_string(path) else {
        return (Vec::new(), None);
    };
    let mut entries = Vec::new();
    let mut session = None;
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if let Some(id) = v.get("session").and_then(Value::as_str) {
            session = Some(id.to_owned());
            continue;
        }
        let role = Role::from_tag(v.get("role").and_then(Value::as_str).unwrap_or(""));
        let text = v
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        entries.push(Entry { role, text });
    }
    (entries, session)
}

pub fn save_history(path: &Path, entries: &[Entry], session: Option<&str>) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut out = String::new();
    if let Some(id) = session {
        out.push_str(&serde_json::json!({ "session": id }).to_string());
        out.push('\n');
    }
    for e in entries {
        out.push_str(&serde_json::json!({ "role": e.role.tag(), "text": e.text }).to_string());
        out.push('\n');
    }
    std::fs::write(path, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_claude_stream() {
        let init: Value =
            serde_json::from_str(r#"{"type":"system","subtype":"init","session_id":"abc"}"#)
                .unwrap();
        assert!(matches!(&parse_claude(&init)[..], [Event::Session(s)] if s == "abc"));
        let a: Value = serde_json::from_str(
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"좋아"},{"type":"tool_use","name":"Edit","input":{"file_path":"sprites/a.canvas"}}]}}"#,
        )
        .unwrap();
        let ev = parse_claude(&a);
        assert_eq!(ev.len(), 2);
        assert!(matches!(&ev[1], Event::Entry(e) if e.text == "Edit sprites/a.canvas"));
        let r: Value =
            serde_json::from_str(r#"{"type":"result","is_error":false,"session_id":"abc"}"#)
                .unwrap();
        assert!(matches!(parse_claude(&r).last(), Some(Event::Done(true))));
    }

    #[test]
    fn parses_agy_stream() {
        let lines = [
            r#"{"event":"init","conversation_id":"c1","init":{"cwd":"x","tools":[],"permission_mode":"request-review"}}"#,
            r#"{"event":"step_update","step_update":{"conversation_id":"c1","step_index":1,"state":"ACTIVE","step_type":"agent_response","text_delta":"슬라임을 "}}"#,
            r#"{"event":"step_update","step_update":{"conversation_id":"c1","step_index":1,"state":"DONE","step_type":"agent_response","text_delta":"만들게요"}}"#,
            r#"{"event":"step_update","step_update":{"conversation_id":"c1","step_index":4,"state":"DONE","step_type":"tool","tool_name":"run_command","duration_seconds":0.07,"tool_info":{"name":"run_command","parameters":{"CommandLine":"echo hello_headless_demo"},"output":"hello_headless_demo\r\n"}}}"#,
            r#"{"event":"result","result":{"conversation_id":"c1","status":"SUCCESS","response":"만들게요","num_turns":1}}"#,
        ];
        let mut p = AgyParser::default();
        let ev: Vec<Event> = lines
            .iter()
            .flat_map(|l| p.parse(&serde_json::from_str(l).unwrap()))
            .collect();
        assert!(matches!(&ev[0], Event::Session(s) if s == "c1"));
        assert!(
            matches!(&ev[1], Event::Entry(e) if e.role == Role::Agent && e.text == "슬라임을 만들게요")
        );
        assert!(
            matches!(&ev[2], Event::Entry(e) if e.text == "run_command echo hello_headless_demo")
        );
        assert!(matches!(ev.last(), Some(Event::Done(true))));

        let err = r#"{"event":"result","result":{"conversation_id":"c1","status":"ERROR","error":"unknown model"}}"#;
        let ev = AgyParser::default().parse(&serde_json::from_str(err).unwrap());
        assert!(matches!(&ev[1], Event::Entry(e) if e.text == "unknown model"));
        assert!(matches!(ev.last(), Some(Event::Done(false))));
    }

    #[test]
    fn history_roundtrip() {
        let dir = std::env::temp_dir().join(format!("wc-hist-{}", std::process::id()));
        let p = dir.join("h.jsonl");
        let e = vec![
            Entry {
                role: Role::User,
                text: "슬라임 그려 줘\n두 줄".into(),
            },
            Entry {
                role: Role::Agent,
                text: "완료".into(),
            },
        ];
        save_history(&p, &e, Some("sid")).unwrap();
        let (back, sid) = load_history(&p);
        assert_eq!(sid.as_deref(), Some("sid"));
        assert_eq!(back.len(), 2);
        assert_eq!(back[0].text, "슬라임 그려 줘\n두 줄");
        let _ = std::fs::remove_dir_all(dir);
    }
}
