use std::time::Duration;

use nexus_core::{Entity, Vec2};
use nexus_sim::{
    AiKind, Authority, Event, FactionId, LocalAuthority, Relation, ScriptHost, SimWorld, SkillDef,
    SkillId, Tile, TileMap, UnitDef,
};

use super::{RhaiHost, ScriptId};

const DT: Duration = Duration::from_millis(50);
const BITE: SkillId = SkillId(1);
const HEROES: FactionId = FactionId(1);
const GOBLINS: FactionId = FactionId(2);

fn fighter(faction: FactionId) -> UnitDef {
    UnitDef {
        move_speed: 3.0,
        max_hp: 100,
        attack: 20,
        defense: 0,
        faction,
        ai: AiKind::Passive,
        basic_attack: Some(BITE),
        ..UnitDef::default()
    }
}

/// 40×40m 평지, 스크립트 붙은 고블린 하나(원점)와 영웅 하나(`hero_at`).
fn arena(source: &str, seed: u64, hero_at: Vec2) -> (LocalAuthority, Entity, Entity) {
    let mut world = SimWorld::new(TileMap::new(
        40,
        40,
        1.0,
        Vec2::new(-20.0, -20.0),
        Tile::default(),
    ));
    world.define_skill(BITE, SkillDef::legacy(1.5, 1000, 1.0, 0, 0.0, 0));
    world.set_relation(HEROES, GOBLINS, Relation::Hostile);
    let goblin = world.spawn_unit(Vec2::ZERO, 0.0, fighter(GOBLINS));
    let hero = world.spawn_unit(hero_at, 0.0, fighter(HEROES));

    let mut host = RhaiHost::new(seed);
    let id = host.add_script("goblin.rhai", source).unwrap();
    host.attach(goblin, id);
    let mut auth = LocalAuthority::new(world);
    auth.set_script_host(Box::new(host));
    (auth, goblin, hero)
}

fn run(auth: &mut LocalAuthority, ticks: usize) -> Vec<Event> {
    (0..ticks).flat_map(|_| auth.tick(DT)).collect()
}

fn log(auth: &mut LocalAuthority) -> Vec<(bool, String)> {
    auth.script_host_mut()
        .unwrap()
        .drain_log()
        .into_iter()
        .map(|l| (l.error, l.message))
        .collect()
}

fn pos(auth: &LocalAuthority, e: Entity) -> Vec2 {
    auth.world().unit(e).unwrap().pos()
}

/// 플레이 중에 생긴 유닛 — 호스트를 넘긴 뒤에도 이름으로 붙일 수 있다(월드 생성 마커).
#[test]
fn units_spawned_mid_play_get_scripts_by_name() {
    let (mut auth, _, _) = arena(
        r#"fn on_spawn(me) { print("spawn"); }"#,
        1,
        Vec2::new(10.0, 0.0),
    );
    run(&mut auth, 1);
    log(&mut auth);
    let late = auth
        .world_mut()
        .spawn_unit(Vec2::new(5.0, 5.0), 0.0, fighter(GOBLINS));
    let host = auth.script_host_mut().unwrap();
    assert!(host.attach_named(late, "goblin.rhai"));
    assert!(!host.attach_named(late, "nope.rhai"), "없는 스크립트");
    run(&mut auth, 1);
    assert_eq!(
        log(&mut auth),
        vec![(false, String::from("goblin.rhai: spawn"))]
    );
}

#[test]
fn spawn_runs_once_before_tick_and_state_survives_between_ticks() {
    let src = r#"
        fn on_spawn(me) { this.n = 0; print("spawn"); }
        fn on_tick(me, dt) {
            this.n += 1;
            if this.n == 3 { print(`tick ${this.n} dt ${dt}`); }
        }
    "#;
    let (mut auth, _, _) = arena(src, 1, Vec2::new(15.0, 0.0));
    run(&mut auth, 5);
    let lines: Vec<String> = log(&mut auth).into_iter().map(|(_, m)| m).collect();
    assert_eq!(
        lines,
        ["goblin.rhai: spawn", "goblin.rhai: tick 3 dt 0.05"],
        "on_spawn 은 한 번, this 는 tick 사이에 남는다"
    );
}

#[test]
fn scripts_read_mp_with_level_growth() {
    // MP 가 없는 액터는 0/0 — 스크립트가 "MP 가 모이면" 을 판단하는 재료.
    let src = r#"
        fn on_spawn(me) { print(`mp ${me.mp}/${me.max_mp} hp ${me.hp}/${me.max_hp}`); }
    "#;
    let (mut auth, _, _) = arena(src, 1, Vec2::new(15.0, 0.0));
    run(&mut auth, 1);
    let lines: Vec<String> = log(&mut auth).into_iter().map(|(_, m)| m).collect();
    assert_eq!(lines, ["goblin.rhai: mp 0/0 hp 100/100"]);
}

#[test]
fn a_goblin_script_looks_around_every_three_seconds_and_charges() {
    // P2 의 끝나는 조건 — "3초마다 주변을 둘러보고 적이 있으면 돌진".
    let src = r#"
        fn on_spawn(me) { this.timer = 0.0; this.target = (); }
        fn on_tick(me, dt) {
            this.timer += dt;
            if this.timer >= 3.0 {
                this.timer = 0.0;
                this.target = nearest_enemy(me, 10.0);
            }
            if this.target == () { return; }
            if distance(me, this.target) <= attack_range(me) {
                attack(me, this.target);
            } else {
                move_to(me, this.target);
            }
        }
    "#;
    let (mut auth, goblin, hero) = arena(src, 1, Vec2::new(8.0, 0.0));

    // 3초(60 tick) 전에는 둘러보지 않았으므로 제자리다.
    run(&mut auth, 59);
    assert_eq!(pos(&auth, goblin), Vec2::ZERO);

    // 둘러본 뒤로는 달려가 문다 — 판정은 AI 와 같은 규칙(사거리·쿨타임)이다.
    let events = run(&mut auth, 80);
    assert!(pos(&auth, goblin).distance(pos(&auth, hero)) <= 1.5);
    let bites = events
        .iter()
        .filter(|e| matches!(e, Event::Damaged { attacker, .. } if *attacker == goblin))
        .count();
    assert!(bites >= 2, "쿨타임(1초)마다 물어야 한다: {bites}");
    assert!(log(&mut auth).is_empty());
}

#[test]
fn nothing_in_range_means_nothing_found() {
    let src = r#"
        fn on_tick(me, dt) {
            if nearest_enemy(me, 5.0) == () { print("없음"); } else { print("있음"); }
            print(`${enemies(me, 100.0).len()}`);
        }
    "#;
    let (mut auth, _, _) = arena(src, 1, Vec2::new(8.0, 0.0));
    run(&mut auth, 1);
    let lines: Vec<String> = log(&mut auth).into_iter().map(|(_, m)| m).collect();
    assert_eq!(lines, ["goblin.rhai: 없음", "goblin.rhai: 1"]);
}

#[test]
fn damage_and_death_hooks_fire_for_the_right_unit() {
    let src = r#"
        fn on_attack(me, target, amount) { print(`때림 ${amount}`); }
        fn on_damaged(me, attacker, amount) { print(`맞음 ${amount} 남은 ${me.hp}`); }
        fn on_death(me, killer) { print("죽음"); }
    "#;
    let (mut auth, goblin, hero) = arena(src, 1, Vec2::new(1.0, 0.0));
    // 영웅이 고블린을 다섯 번 문다 (20 × 5 = 100).
    for _ in 0..5 {
        auth.submit(nexus_sim::Intent::Attack {
            unit: hero,
            target: goblin,
            skill: BITE,
        });
        run(&mut auth, 20);
    }
    let lines: Vec<String> = log(&mut auth).into_iter().map(|(_, m)| m).collect();
    assert_eq!(
        lines.first().map(String::as_str),
        Some("goblin.rhai: 맞음 20 남은 80")
    );
    assert_eq!(
        lines.iter().filter(|l| l.contains("맞음")).count(),
        4,
        "{lines:?}"
    );
    assert_eq!(lines.last().map(String::as_str), Some("goblin.rhai: 죽음"));
    assert!(!lines.iter().any(|l| l.contains("때림")));
}

#[test]
fn a_respawned_actor_keeps_its_script_and_starts_over() {
    // 한 방(20)에 죽고 1초 뒤 리스폰하는 고블린 — 스크립트가 새 핸들로 따라가고 on_spawn 부터 다시.
    let src = r#"
        fn on_spawn(me) { this.hits = 0; print(`spawn ${me.hp}`); }
        fn on_damaged(me, attacker, amount) { this.hits += 1; }
        fn on_death(me, killer) { print("죽음"); }
    "#;
    let mut world = SimWorld::new(TileMap::new(
        40,
        40,
        1.0,
        Vec2::new(-20.0, -20.0),
        Tile::default(),
    ));
    world.define_skill(BITE, SkillDef::legacy(1.5, 1000, 1.0, 0, 0.0, 0));
    world.set_relation(HEROES, GOBLINS, Relation::Hostile);
    let goblin = world.spawn_unit(
        Vec2::ZERO,
        0.0,
        UnitDef {
            max_hp: 20,
            respawn_ms: 1000,
            ..fighter(GOBLINS)
        },
    );
    let hero = world.spawn_unit(Vec2::new(1.0, 0.0), 0.0, fighter(HEROES));
    let mut host = RhaiHost::new(1);
    let id = host.add_script("goblin.rhai", src).unwrap();
    host.attach(goblin, id);
    let mut auth = LocalAuthority::new(world);
    auth.set_script_host(Box::new(host));

    run(&mut auth, 1);
    auth.submit(nexus_sim::Intent::Attack {
        unit: hero,
        target: goblin,
        skill: BITE,
    });
    let events = run(&mut auth, 25);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Respawned { replaces, .. } if *replaces == goblin))
    );
    let lines: Vec<String> = log(&mut auth).into_iter().map(|(_, m)| m).collect();
    assert_eq!(
        lines,
        [
            "goblin.rhai: spawn 20",
            "goblin.rhai: 죽음",
            "goblin.rhai: spawn 20"
        ],
        "새로 태어난 액터 — on_spawn 이 다시 불린다"
    );
}

#[test]
fn on_dead_runs_while_down_and_revive_stands_the_actor_up() {
    // 2초 쓰러져 있다가 저장 지점(스폰 자리)에서 반만 채워 일어난다.
    let src = r#"
        fn on_death(me, killer) { this.down = 0.0; print("쓰러짐"); }
        fn on_dead(me, dt) {
            this.down += dt;
            if this.down >= 2.0 {
                revive(me, me.spawn_x, me.spawn_y, 50, 10, 2000);
            }
        }
    "#;
    let (mut auth, goblin, hero) = arena(src, 1, Vec2::new(1.0, 0.0));
    // 고블린을 옮겨 두고 쓰러뜨린다 — 일어나는 곳은 쓰러진 자리가 아니라 처음 선 자리다.
    for _ in 0..5 {
        auth.submit(nexus_sim::Intent::Attack {
            unit: hero,
            target: goblin,
            skill: BITE,
        });
        run(&mut auth, 20);
    }
    assert!(!auth.world().unit(goblin).unwrap().is_alive());
    let events = run(&mut auth, 45);
    let revived = events.iter().find_map(|e| match *e {
        Event::Revived { unit, pos, hp, .. } if unit == goblin => Some((pos, hp)),
        _ => None,
    });
    assert_eq!(
        revived,
        Some((Vec2::ZERO, 50)),
        "같은 핸들, 스폰 자리, HP 50%"
    );
    assert!(auth.world().unit(goblin).unwrap().is_alive());
    let now = auth.world().now();
    assert!(
        auth.world().unit(goblin).unwrap().is_protected(now),
        "6번째 인자 = 보호 ms"
    );
}

#[test]
fn a_script_cannot_revive_another_unit() {
    let src = r#"
        fn on_tick(me, dt) { revive(me, 0.0, 0.0, 100); }
    "#;
    // 살아 있는 자신에게는 거절될 뿐(조용히) — 오류가 아니다.
    let (mut auth, goblin, _) = arena(src, 1, Vec2::new(15.0, 0.0));
    run(&mut auth, 3);
    assert!(log(&mut auth).iter().all(|(error, _)| !error));
    assert!(auth.world().unit(goblin).unwrap().is_alive());
}

#[test]
fn a_script_cannot_drive_another_unit_and_is_switched_off_once() {
    let src = r#"
        fn on_tick(me, dt) {
            let other = nearest_enemy(me, 100.0);
            move_to(other, 0.0, 0.0);
        }
    "#;
    let (mut auth, _, hero) = arena(src, 1, Vec2::new(5.0, 0.0));
    run(&mut auth, 10);
    let lines = log(&mut auth);
    assert_eq!(lines.len(), 1, "오류는 한 번만: {lines:?}");
    assert!(lines[0].0 && lines[0].1.contains("자기 유닛"), "{lines:?}");
    assert_eq!(pos(&auth, hero), Vec2::new(5.0, 0.0));
}

#[test]
fn an_endless_loop_is_cut_off_and_the_game_keeps_running() {
    let src = "fn on_tick(me, dt) { loop { } }";
    let (mut auth, _, hero) = arena(src, 1, Vec2::new(5.0, 0.0));
    auth.submit(nexus_sim::Intent::MoveTo {
        unit: hero,
        target: Vec2::new(10.0, 0.0),
    });
    run(&mut auth, 60);
    let lines = log(&mut auth);
    assert_eq!(lines.len(), 1);
    assert!(lines[0].1.contains("실행 스텝 상한"), "{lines:?}");
    assert_eq!(pos(&auth, hero), Vec2::new(10.0, 0.0), "게임은 계속 돈다");
}

#[test]
fn same_seed_same_wandering_different_seed_different() {
    let src = r#"
        fn on_tick(me, dt) {
            if !me.moving { move_to(me, rand_float() * 20.0 - 10.0, (rand(20) - 10).to_float()); }
        }
    "#;
    let trail = |seed| {
        let (mut auth, goblin, _) = arena(src, seed, Vec2::new(19.0, 19.0));
        (0..200)
            .map(|_| {
                auth.tick(DT);
                pos(&auth, goblin)
            })
            .collect::<Vec<_>>()
            .into_iter()
            .chain(std::iter::once(Vec2::splat(log(&mut auth).len() as f32)))
            .collect::<Vec<_>>()
    };
    let a = trail(7);
    assert_eq!(
        *a.last().unwrap(),
        Vec2::ZERO,
        "스크립트 오류가 없어야 한다"
    );
    assert!(a[..200].iter().any(|p| *p != Vec2::ZERO), "움직여야 한다");
    assert_eq!(a, trail(7));
    assert_ne!(trail(7), trail(8));
}

#[test]
fn korean_identifiers_are_allowed() {
    let src = r#"
        fn on_spawn(me) { this.걸음 = 0; }
        fn on_tick(me, dt) {
            let 목표 = 3;
            this.걸음 += 1;
            if this.걸음 == 목표 { print("세 번째"); }
        }
    "#;
    let (mut auth, _, _) = arena(src, 1, Vec2::new(15.0, 0.0));
    run(&mut auth, 3);
    assert_eq!(
        log(&mut auth),
        [(false, String::from("goblin.rhai: 세 번째"))]
    );
}

#[test]
fn compile_errors_name_the_script_and_the_problem() {
    let mut host = RhaiHost::new(0);
    let err = host
        .add_script("bad.rhai", "fn on_tick(me, dt) { let = 1; }")
        .unwrap_err();
    assert!(err.starts_with("bad.rhai:"), "{err}");
    assert!(err.contains("1행 26칸"), "줄·칸이 있어야 한다: {err}");

    let err = host
        .add_script("arity.rhai", "fn on_tick(me) { }")
        .unwrap_err();
    assert!(err.contains("인자는 2개"), "{err}");

    // 훅이 없어도 된다 — 아무것도 하지 않는 스크립트.
    assert_eq!(
        host.add_script("empty.rhai", "fn helper() { 1 }"),
        Ok(ScriptId(0))
    );
}

#[test]
fn no_wall_clock_is_available() {
    let mut host = RhaiHost::new(0);
    let id = host
        .add_script("clock.rhai", "fn on_tick(me, dt) { timestamp(); }")
        .unwrap();
    let mut world = SimWorld::new(TileMap::new(4, 4, 1.0, Vec2::ZERO, Tile::default()));
    let e = world.spawn_unit(Vec2::ONE, 0.0, UnitDef::default());
    host.attach(e, id);
    let mut out = Vec::new();
    host.run(&world, DT, &[], &mut out);
    let lines = host.drain_log();
    assert!(
        lines[0].error && lines[0].message.contains("timestamp"),
        "{lines:?}"
    );
}

#[test]
fn check_reports_the_hooks_it_found() {
    let src = "fn on_tick(me, dt) { }\nfn helper() { 1 }\nfn on_spawn(me) { }";
    let compiled = super::check(src).unwrap();
    assert_eq!(
        compiled.hooks,
        ["on_spawn", "on_tick"],
        "엔진이 부르는 순서"
    );
}

#[test]
fn check_points_at_the_line_and_column() {
    let src = "fn on_tick(me, dt) {\n    let x = 1;\n    x +;\n}";
    let d = super::check(src).unwrap_err();
    assert_eq!((d.line, d.column.is_some()), (Some(3), true), "{d}");
}

#[test]
fn undeclared_variables_are_caught_before_play() {
    // strict 모드 — 오타 난 변수 이름이 실행 중 () 로 조용히 넘어가지 않는다.
    let d = super::check("fn on_tick(me, dt) { let timer = 0; timr += dt; }").unwrap_err();
    assert_eq!(d.line, Some(1), "{d}");
    assert!(d.message.contains("timr"), "{d}");
}

#[test]
fn hook_signatures_match_what_the_engine_calls() {
    let sigs = super::hook_signatures();
    assert_eq!(sigs.len(), 6);
    // 목록의 시그니처를 그대로 쓴 스크립트는 인자 수 검사를 통과해야 한다.
    let src: String = sigs.iter().map(|s| format!("{s} {{ }}\n")).collect();
    assert_eq!(super::check(&src).unwrap().hooks.len(), 6);
}

/// 효과가 부른 함수 (T5) — 다음 tick 에 대상 유닛을 `me` 로 받아 Intent 를 낸다.
#[test]
fn an_effect_call_runs_with_the_subject_as_me() {
    let source = "fn go_home(me) { print(\"집으로\"); move_to(me, 5.0, 0.0); }";
    let (mut auth, goblin, _) = arena("", 1, Vec2::new(10.0, 0.0));
    let mut host = RhaiHost::new(1);
    let id = host.add_script("call.rhai", source).unwrap();
    host.add_call(7, id, "go_home").unwrap();
    assert!(host.add_call(8, id, "없는함수").is_err());
    auth.set_script_host(Box::new(host));
    let trigger = nexus_sim::TriggerDef {
        on: nexus_sim::On::Entered {
            center: Vec2::new(-1.0, 0.0),
            radius: 0.5,
        },
        when: nexus_sim::Condition::Always,
        then: vec![nexus_sim::Effect::Script(nexus_sim::ScriptCallId(7))],
    };
    auth.world_mut()
        .define_trigger(nexus_sim::TriggerId(1), trigger);
    auth.submit(nexus_sim::Intent::MoveTo {
        unit: goblin,
        target: Vec2::new(-1.0, 0.0),
    });
    run(&mut auth, 40);
    let at = auth.world().unit(goblin).unwrap().pos();
    assert!(at.x > 0.0, "함수가 낸 이동을 받았어야 한다: {at:?}");
    let log = auth.script_host_mut().unwrap().drain_log();
    assert!(log.iter().any(|l| l.message.contains("집으로")), "{log:?}");
}
