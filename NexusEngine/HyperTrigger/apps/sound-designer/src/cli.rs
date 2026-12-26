//! 창 없이 쓰는 명령.

use std::path::{Path, PathBuf};

use nexus_sound::analyze::BANDS;
use nexus_sound::{Clip, Library, Report, Sound, check, check_set, library, measure, render, wav};

use crate::Dirs;
use crate::picture::Picture;

pub const USAGE: &str = "\
sound-designer — 텍스트 원본(.sound.ron)으로 효과음을 만든다

  (명령 없음)                      편집 화면을 연다
  open    <이름>                   그 소리를 고른 채로 편집 화면을 연다
  format                           원본을 표준 모양으로 다시 적는다 (소리는 그대로)
  list                             원본 목록과 게임 반영 상태
  check   [이름…]                  원본 검사 — 오류가 있으면 실패로 끝난다
  compare [이름…]                  이전 게임 소리와 나란히 재기
  measure <파일.wav>…              아무 wav 나 재기
  render  <이름…> -o <폴더>        게임에 넣지 않고 wav 로만 (변주 포함)
  picture <이름…> -o <폴더>        파형·스펙트로그램 PNG (위 이전, 아래 새 소리)
  export  <이름…> | --all          게임 폴더로 내보내기 (처음 덮는 소리는 sounds/backup 에 남는다)
  restore <이름…>                  내보내기 전의 게임 소리로 되돌리기

이름에는 앞부분만 쓰고 * 를 붙일 수 있다 (wpn_*). 폴더는 --sounds, --audio 로 바꾼다.";

pub fn run(command: &str, args: &[String], dirs: &Dirs) -> Result<(), String> {
    if matches!(command, "help" | "--help" | "-h") {
        println!("{USAGE}");
        return Ok(());
    }
    let mut names = Vec::new();
    let mut out = None;
    let mut all = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-o" => out = it.next().map(PathBuf::from),
            "--all" => all = true,
            other if other.starts_with('-') => return Err(format!("모르는 옵션: {other}")),
            other => names.push(other.to_owned()),
        }
    }
    if command == "measure" {
        header();
        for name in &names {
            row(name, &measure(&library::read_clip(Path::new(name))?));
        }
        return Ok(());
    }

    let lib = Library::open(&dirs.sounds);
    for e in &lib.errors {
        eprintln!("읽지 못함 — {e}");
    }
    let picked = pick(&lib, &names)?;
    if command == "format" {
        for s in picked {
            library::write(&lib.path_of(s), s.to_text()?.as_bytes())?;
        }
        for s in lib.templates.values() {
            let path = lib
                .dir
                .join(library::TEMPLATES)
                .join(format!("{}.sound.ron", s.name));
            library::write(&path, s.to_text()?.as_bytes())?;
        }
        return Ok(());
    }
    let need_names = || {
        if names.is_empty() && !all {
            Err(String::from("이름을 적거나 --all 을 붙이세요"))
        } else {
            Ok(())
        }
    };
    let need_out = || {
        out.clone()
            .ok_or_else(|| String::from("-o <폴더> 가 필요합니다"))
    };
    match command {
        "list" => {
            let states = each(&picked, |s| lib.is_exported(s, &dirs.audio));
            for (s, same) in picked.iter().zip(states) {
                println!(
                    "{:<10} {:<28} {:.2}초 변주 {}  {}  {}",
                    s.folder,
                    s.name,
                    s.seconds,
                    s.variants,
                    if same { "반영됨" } else { "미반영" },
                    s.note
                );
            }
        }
        "check" => {
            let mut errors = lib.errors.len();
            let results = each(&picked, |s| {
                let mut issues = check_set(s);
                match render(s, 0, &lib.samples) {
                    Ok(clip) => issues.extend(check(s, &measure(&clip))),
                    Err(text) => issues.push(nexus_sound::Issue { error: true, text }),
                }
                issues
            });
            for (s, issues) in picked.iter().zip(results) {
                for i in issues {
                    errors += usize::from(i.error);
                    let kind = if i.error { "오류" } else { "주의" };
                    println!("{kind}  {:<28} {}", s.name, i.text);
                }
            }
            println!("{}개 검사, 오류 {errors}개", picked.len());
            if errors > 0 {
                return Err(String::from("오류가 있습니다"));
            }
        }
        "compare" => {
            header();
            for pair in each(&picked, |s| both(&lib, s, dirs)) {
                let (old, new) = pair?;
                if let Some(old) = old {
                    row("  이전", &measure(&old));
                }
                row(&new.0, &measure(&new.1));
            }
        }
        "render" => {
            need_names()?;
            let out = need_out()?;
            for s in &picked {
                for v in 0..s.variants {
                    let clip = render(s, v, &lib.samples)?;
                    let name = library::variant_name(&s.name, v);
                    library::write(&out.join(format!("{name}.wav")), &wav::encode(&clip))?;
                }
                println!("{} — {}개", s.name, s.variants);
            }
        }
        "picture" => {
            need_names()?;
            let out = need_out()?;
            for s in &picked {
                let (old, new) = both(&lib, s, dirs)?;
                let seconds = old.as_ref().map_or(0.0, Clip::seconds).max(new.1.seconds());
                let make = |c: &Clip| Picture::of(c, seconds, 560, 60, 150);
                let mut picture = make(old.as_ref().unwrap_or(&new.1));
                if old.is_some() {
                    picture.stack(&make(&new.1));
                }
                picture.save(&out.join(format!("{}.png", s.name)))?;
            }
        }
        "export" => {
            need_names()?;
            let mut files = 0;
            for n in each(&picked, |s| lib.export(s, &dirs.audio)) {
                files += n?;
            }
            println!(
                "효과음 {}종, 파일 {files}개 → {}",
                picked.len(),
                dirs.audio.display()
            );
        }
        "restore" => {
            need_names()?;
            for s in &picked {
                lib.restore(s, &dirs.audio)?;
                println!("되돌림 — {}", s.name);
            }
        }
        other => return Err(format!("모르는 명령: {other}\n\n{USAGE}")),
    }
    Ok(())
}

/// 소리마다의 일을 코어 수만큼 나눠 한다. 차례는 그대로.
fn each<T: Send>(sounds: &[&Sound], work: impl Fn(&Sound) -> T + Sync) -> Vec<T> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(8));
    let size = sounds.len().div_ceil(threads).max(1);
    let work = &work;
    std::thread::scope(|scope| {
        let handles: Vec<_> = sounds
            .chunks(size)
            .map(|part| scope.spawn(move || part.iter().map(|s| work(s)).collect::<Vec<_>>()))
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().expect("소리를 계산하는 스레드"))
            .collect()
    })
}

type Pair = (Option<Clip>, (String, Clip));

fn both(lib: &Library, sound: &Sound, dirs: &Dirs) -> Result<Pair, String> {
    let new = render(sound, 0, &lib.samples).map_err(|e| format!("{}: {e}", sound.name))?;
    Ok((lib.original(sound, &dirs.audio), (sound.name.clone(), new)))
}

fn pick<'a>(lib: &'a Library, names: &[String]) -> Result<Vec<&'a Sound>, String> {
    if names.is_empty() {
        return Ok(lib.sounds.values().collect());
    }
    let mut out: Vec<&Sound> = Vec::new();
    for name in names {
        let before = out.len();
        match name.strip_suffix('*') {
            Some(head) => out.extend(lib.sounds.values().filter(|s| s.name.starts_with(head))),
            None => out.extend(lib.sounds.get(name)),
        }
        if out.len() == before {
            return Err(format!("{name} 라는 원본이 없습니다"));
        }
    }
    Ok(out)
}

fn header() {
    print!(
        "{:<28} {:>5} {:>6} {:>6} {:>6} {:>5} {:>6} {:>6}",
        "name", "sec", "peak", "loud", "attack", "body", "tail", "bright"
    );
    for (_, low, _) in BANDS {
        print!(" {:>5}", format!("{low:.0}+"));
    }
    println!();
}

fn row(name: &str, r: &Report) {
    print!(
        "{name:<28} {:>5.2} {:>6.1} {:>6.1} {:>6.1} {:>5.2} {:>6.0} {:>6.0}",
        r.seconds, r.peak, r.loud, r.attack, r.body, r.tail, r.bright
    );
    for b in r.bands {
        print!(" {:>4.0}%", b * 100.0);
    }
    println!();
}
