//! 월드맵 — 프로젝트의 `worlds/` 를 열어 게임이 아는 모양으로 바꾼다.
//!
//! | | |
//! |---|---|
//! | 형식 | `nexus-world` (`worlds/world.json` · `worlds/<맵>/map.json` + PNG) — 도구 `apps/world-designer` 와 같다 |
//! | 바꾸기 | 맵의 블록·소품·광원·환경은 [`GameSpec`] 으로, 지형·거점·출구·상호작용은 [`Place`] 로 |
//! | 남는 것 | 무기·플레이어·이동 능력은 `game.json` 것 그대로 — 맵이 바뀌어도 같다 |
//! | 적 종류 | 맵에는 이름(`trooper`)만 있다. 수치는 `game.json` 에서 같은 모델을 쓰는 적, 없으면 [`archetype`] |
//!
//! `worlds/world.json` 이 없는 프로젝트는 지금까지처럼 `game.json` 하나로 돈다.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use nexus_core::{Vec2, Vec3};
use nexus_world::{Map, MapKind, TerrainSpec, WorldCatalog, WorldManifest, map_id_ok};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::sim::Aabb;
use crate::sim::place::{Camp, Exit, Interact, Mission, MissionCamp, Place, Region};
use crate::sim::rank::MAX_LEVEL;
use crate::spec::{EnemySpec, GameSpec, PropSpec, ShotSpec};

/// 맵 폴더.
pub const WORLDS_DIR: &str = "worlds";
const MANIFEST_FILE: &str = "world.json";
const MAP_FILE: &str = "map.json";

/// 프로젝트의 맵 목록.
#[derive(Clone, Debug)]
pub struct WorldSet {
    dir: PathBuf,
    pub manifest: WorldManifest,
}

/// 연 맵.
#[derive(Clone, Debug)]
pub struct Level {
    pub id: String,
    pub name: String,
    /// 시작한 스폰.
    pub spawn: String,
    /// 맵과 `game.json` 을 합친 명세.
    pub spec: GameSpec,
    pub place: Place,
    pub terrain: Option<TerrainSpec>,
    pub music: Music,
}

/// 맵의 배경음악 — 맵 목록의 `"music": {"explore": …, "combat": …, "boss": …}`.
/// 적지 않으면 `bgm_<맵 id>_explore`·`bgm_<맵 id>_combat`·`bgm_boss`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Music {
    pub explore: String,
    pub combat: String,
    pub boss: String,
}

impl Music {
    fn of(id: &str, given: Option<&serde_json::Value>) -> Self {
        let pick = |key: &str, or: String| {
            let v = given.and_then(|g| g.get(key)?.as_str());
            v.map_or(or, str::to_owned)
        };
        Self {
            explore: pick("explore", format!("bgm_{id}_explore")),
            combat: pick("combat", format!("bgm_{id}_combat")),
            boss: pick("boss", String::from("bgm_boss")),
        }
    }
}

/// 맵 목록에 덧붙인 이름들 (`free_when`·`needs`).
fn names(entry: &nexus_world::WorldMapEntry, key: &str) -> Vec<String> {
    let list = entry.extra.get(key).and_then(serde_json::Value::as_array);
    let texts = list.into_iter().flatten().filter_map(|v| v.as_str());
    texts.map(str::to_owned).collect()
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// 필드 이름이 같은 타입끼리 옮긴다 (`nexus-world` ↔ `spec.rs`).
fn convert<T: DeserializeOwned>(from: &impl Serialize, what: &str) -> Result<T, String> {
    serde_json::to_value(from)
        .and_then(serde_json::from_value)
        .map_err(|e| format!("{what}: {e}"))
}

impl WorldSet {
    /// 습격대에 넣을 적 — 거점과 같은 수치.
    #[must_use]
    pub fn raider(kind: &str, base: &GameSpec) -> EnemySpec {
        enemy_of(kind, base, &WorldCatalog::draft())
    }

    /// 맵의 화면 이름.
    #[must_use]
    pub fn name_of(&self, id: &str) -> Option<String> {
        let maps = &self.manifest.maps;
        maps.iter().find(|m| m.id == id).map(|m| m.name.clone())
    }

    /// 프로젝트의 맵 목록을 읽는다. 맵이 없는 프로젝트면 `Ok(None)`.
    ///
    /// # Errors
    /// 목록 파일이 깨졌으면.
    pub fn open(project: &Path) -> Result<Option<Self>, String> {
        let dir = project.join(WORLDS_DIR);
        let path = dir.join(MANIFEST_FILE);
        if !path.is_file() {
            return Ok(None);
        }
        let manifest = WorldManifest::from_json(&read(&path)?)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Some(Self { dir, manifest }))
    }

    /// 맵 파일을 읽는다.
    ///
    /// # Errors
    /// 없거나 깨졌으면.
    pub fn read_map(&self, id: &str) -> Result<Map, String> {
        if !map_id_ok(id) {
            return Err(format!("맵 이름 {id:?} 을 쓸 수 없음"));
        }
        let dir = self.dir.join(id);
        let json = read(&dir.join(MAP_FILE))?;
        let height = std::fs::read(dir.join("height.png")).ok();
        let layers = std::fs::read(dir.join("layers.png")).ok();
        Map::from_parts(&json, height.as_deref(), layers.as_deref())
            .map_err(|e| format!("맵 {id}: {e}"))
    }

    /// 맵을 연다. `spawn` 이 비었거나 없으면 첫 스폰에서 시작한다.
    ///
    /// # Errors
    /// 맵을 읽지 못하거나 스폰이 없으면.
    pub fn load(&self, id: &str, spawn: &str, base: &GameSpec) -> Result<Level, String> {
        let map = self.read_map(id)?;
        let mut level = build(id, &map, spawn, base)?;
        let own = self.manifest.maps.iter().find(|m| m.id == id);
        level.music = Music::of(id, own.and_then(|m| m.extra.get("music")));
        level.place.missions = self
            .manifest
            .maps
            .iter()
            .filter(|m| m.kind != MapKind::Lobby)
            .map(|m| {
                let to = self.read_map(&m.id);
                let mut camps: Vec<MissionCamp> = (to.iter())
                    .flat_map(|to| {
                        to.encounters
                            .iter()
                            .enumerate()
                            .map(move |(n, e)| (to, n, e))
                    })
                    .map(|(to, n, e)| MissionCamp {
                        name: camp_name(to, Vec3::from(e.pos), n),
                        level: camp_level(&e.extra),
                        boss: e.enemies.iter().any(|g| g.kind.starts_with("boss_")),
                    })
                    .collect();
                camps.sort_by_key(|c| c.level);
                let level = |c: Option<&MissionCamp>| c.map_or(1, |c| c.level);
                let (lo, hi) = (level(camps.first()), level(camps.last()));
                let given = |key: &str| m.extra.get(key).and_then(serde_json::Value::as_str);
                Mission {
                    map: m.id.clone(),
                    name: m.name.clone(),
                    detail: match &to {
                        Ok(to) => format!(
                            "{:.0} × {:.0}m · 거점 {} · 레벨 {lo}~{hi}",
                            to.size[0],
                            to.size[1],
                            camps.len(),
                        ),
                        Err(_) => String::from("열 수 없음"),
                    },
                    about: given("about").unwrap_or("").to_owned(),
                    art: given("art").map_or_else(|| format!("region_{}", m.id), str::to_owned),
                    dungeons: Vec::new(),
                    free_when: names(m, "free_when"),
                    needs: names(m, "needs"),
                    readable: to.is_ok(),
                    freed: false,
                    levels: (lo, hi),
                    camps,
                    open: to.is_ok(),
                }
            })
            .collect();
        Ok(level)
    }
}

/// 적 종류의 기본 수치 — `game.json` 에 같은 모델의 적이 없을 때.
fn archetype(kind: &str) -> EnemySpec {
    let base = EnemySpec {
        name: String::from("경비 봇"),
        pos: [0.0; 3],
        health: 60,
        speed: 2.8,
        damage: 6,
        attack_range: 26.0,
        fire_rate: 2.0,
        accuracy: 0.45,
        height: 1.82,
        color: [0.5, 0.52, 0.56],
        model: String::from("bot_trooper"),
        guard: 0.0,
        shield: 0,
        organic: false,
        shot: ShotSpec::hitscan(),
    };
    match kind {
        "training" => EnemySpec {
            name: String::from("연습 봇"),
            health: 40,
            speed: 2.4,
            damage: 4,
            attack_range: 20.0,
            fire_rate: 1.4,
            accuracy: 0.35,
            height: 1.76,
            model: String::from("bot_training"),
            ..base
        },
        "heavy" => EnemySpec {
            name: String::from("헤비 봇"),
            health: 150,
            speed: 1.7,
            damage: 14,
            attack_range: 30.0,
            fire_rate: 1.0,
            height: 1.94,
            shield: 60,
            model: String::from("bot_heavy"),
            shot: ShotSpec {
                size: 0.16,
                color: [0.75, 0.35, 1.0],
                ..ShotSpec::bolt(16.0)
            },
            ..base
        },
        // 빠르게 붙어 칼날로 벤다 — 회피로 흘리거나 다가오기 전에 쓰러뜨린다
        "assassin" => EnemySpec {
            name: String::from("암살자 봇"),
            health: 80,
            speed: 6.4,
            damage: 16,
            attack_range: 2.4,
            fire_rate: 1.1,
            accuracy: 1.0,
            height: 1.89,
            model: String::from("bot_assassin"),
            ..base
        },
        // 짐승 — 기계가 아니라 기절하지 않고, 방사능에 약하다
        "gnawer" => EnemySpec {
            name: String::from("갉이"),
            health: 32,
            speed: 6.6,
            damage: 4,
            attack_range: 1.9,
            fire_rate: 1.0,
            accuracy: 1.0,
            height: 1.0,
            color: [0.5, 0.36, 0.26],
            model: String::from("beast_gnawer"),
            organic: true,
            ..base
        },
        "brute" => EnemySpec {
            name: String::from("들이받이"),
            health: 210,
            speed: 4.4,
            damage: 26,
            attack_range: 3.0,
            fire_rate: 0.7,
            accuracy: 1.0,
            height: 2.4,
            color: [0.42, 0.3, 0.24],
            model: String::from("beast_brute"),
            organic: true,
            ..base
        },
        // 정면은 방패가 막는다 — 돌아서는 것이 느리다
        "shield" => EnemySpec {
            name: String::from("방패 봇"),
            health: 140,
            speed: 2.6,
            damage: 9,
            attack_range: 16.0,
            fire_rate: 1.2,
            height: 2.08,
            model: String::from("bot_shield"),
            guard: 0.85,
            ..base
        },
        // 멀리서 한 발씩 세게 — 빠르지만 보고 피할 수 있는 탄
        "sniper" => EnemySpec {
            name: String::from("저격 봇"),
            health: 55,
            speed: 2.2,
            damage: 28,
            attack_range: 70.0,
            fire_rate: 0.35,
            accuracy: 0.95,
            height: 1.95,
            model: String::from("bot_sniper"),
            shot: ShotSpec {
                size: 0.08,
                color: [0.3, 1.0, 0.45],
                ..ShotSpec::bolt(75.0)
            },
            ..base
        },
        "boss_spider" => EnemySpec {
            name: String::from("거미 워커"),
            health: 900,
            speed: 3.2,
            damage: 18,
            attack_range: 34.0,
            fire_rate: 1.6,
            accuracy: 0.8,
            height: 2.19,
            model: String::from("bot_boss_spider"),
            shot: ShotSpec {
                size: 0.24,
                color: [0.75, 0.35, 1.0],
                blast_radius: 1.8,
                ..ShotSpec::bolt(20.0)
            },
            ..base
        },
        "boss_titan" => EnemySpec {
            name: String::from("타이탄 메크"),
            health: 1500,
            speed: 1.9,
            damage: 30,
            attack_range: 45.0,
            fire_rate: 0.9,
            accuracy: 0.85,
            height: 2.86,
            model: String::from("bot_boss_titan"),
            shot: ShotSpec {
                size: 0.2,
                color: [1.0, 0.55, 0.2],
                blast_radius: 3.2,
                model: String::from("projectile_rocket"),
                ..ShotSpec::bolt(22.0)
            },
            ..base
        },
        _ => base,
    }
}

/// 거점의 지역 레벨 — `map.json` 의 덧붙인 필드 `level`. 없으면 1.
/// 거점 이름 — 그 자리를 품은 지역 이름, 없으면 차례.
fn camp_name(map: &Map, at: Vec3, n: usize) -> String {
    let inside = |c: [f32; 3], size: [f32; 3]| {
        let off = (Vec3::from(c) - at).abs();
        off.cmple(Vec3::from(size) * 0.5).all()
    };
    let region = map.regions.iter().find(|r| inside(r.center, r.size));
    region.map_or_else(|| format!("거점 {}", n + 1), |r| r.name.clone())
}

fn camp_level(extra: &nexus_world::ExtraFields) -> u32 {
    let level = extra.get("level").and_then(serde_json::Value::as_u64);
    level.map_or(1, |l| l.clamp(1, u64::from(MAX_LEVEL)) as u32)
}

fn enemy_of(kind: &str, base: &GameSpec, catalog: &WorldCatalog) -> EnemySpec {
    let fallback = archetype(kind);
    let model = catalog
        .find_enemy(kind)
        .map_or(fallback.model.as_str(), |d| d.model.as_str());
    base.enemies
        .iter()
        .find(|e| e.model == model)
        .cloned()
        .unwrap_or(fallback)
}

/// 거점의 `n` 번째 적이 설 자리 — 반경 안에서 해바라기 씨 배열로 훑으며 막히지 않은 바닥을 찾는다.
fn stand(map: &Map, center: Vec3, radius: f32, (n, total): (usize, usize), height: f32) -> Vec3 {
    const TRIES: usize = 24;
    for k in 0..TRIES {
        let i = (n + k * total) as f32 + 0.5;
        let r = radius
            * 0.9
            * (i / (total * TRIES) as f32 * TRIES as f32 / 2.0)
                .sqrt()
                .min(1.0);
        let (s, c) = (i * 2.399_963).sin_cos();
        let (x, y) = (center.x + c * r, center.y + s * r);
        let Some(z) = map.support_height_below(x, y, center.z + 3.0) else {
            continue;
        };
        let body = Aabb::body(Vec3::new(x, y, z + 0.05), height * 0.33, height + 0.3);
        let blocked =
            map.blocks.iter().any(|b| {
                Aabb::from_center(Vec3::from(b.center), Vec3::from(b.size)).overlaps(&body)
            }) || map
                .props
                .iter()
                .any(|p| p.solid && Vec3::from(p.pos).truncate().distance(Vec2::new(x, y)) < 1.8);
        let flat = map.normal_at(x, y).is_none_or(|n| n.z > 0.8);
        if !blocked && flat && (z - center.z).abs() < 4.0 {
            return Vec3::new(x, y, z + 0.02);
        }
    }
    center
}

/// 맵과 `game.json` 을 합친다.
fn build(id: &str, map: &Map, spawn: &str, base: &GameSpec) -> Result<Level, String> {
    let catalog = WorldCatalog::draft();
    let start = map
        .spawns
        .iter()
        .find(|s| s.id == spawn)
        .or_else(|| map.spawns.first())
        .ok_or_else(|| format!("맵 {id}: 스폰이 없음"))?;

    let mut spec = base.clone();
    spec.title.clone_from(&map.name);
    spec.environment = convert(&map.environment, "환경")?;
    // 텍스처는 블록의 덧붙인 필드 — 없는 맵이 많다
    let mut blocks = serde_json::to_value(&map.blocks).map_err(|e| format!("블록: {e}"))?;
    for b in blocks
        .as_array_mut()
        .into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_object_mut)
    {
        b.entry("texture").or_insert_with(|| serde_json::json!(""));
    }
    spec.blocks = convert(&blocks, "블록")?;
    spec.lights = convert(&map.lights, "광원")?;
    let mut props: Vec<PropSpec> = convert(&map.props, "소품")?;
    props.extend(
        map.interactables
            .iter()
            .filter(|i| !i.model.is_empty())
            .map(|i| PropSpec {
                model: i.model.clone(),
                pos: i.pos,
                yaw_deg: i.yaw_deg,
                height: 0.0,
                solid: true,
            }),
    );
    spec.props = props;
    spec.player.spawn = start.pos;
    spec.player.yaw_deg = start.yaw_deg;

    spec.enemies.clear();
    let mut camps = Vec::new();
    for e in &map.encounters {
        let first = spec.enemies.len();
        let total: usize = e.enemies.iter().map(|k| k.count as usize).sum();
        for group in &e.enemies {
            let enemy = enemy_of(&group.kind, base, &catalog);
            for _ in 0..group.count {
                let n = spec.enemies.len() - first;
                let at = stand(map, Vec3::from(e.pos), e.radius, (n, total), enemy.height);
                spec.enemies.push(EnemySpec {
                    pos: at.to_array(),
                    ..enemy.clone()
                });
            }
        }
        let at = Vec3::from(e.pos);
        let name = camp_name(map, at, camps.len());
        camps.push(Camp {
            name,
            pos: at,
            level: camp_level(&e.extra),
            respawn: e.respawn_seconds,
            members: first..spec.enemies.len(),
            cleared_at: None,
        });
    }
    for note in spec.sanitize() {
        eprintln!("맵 {id} — {note}");
    }
    let enemies = spec.enemies.len();
    for c in &mut camps {
        c.members = c.members.start.min(enemies)..c.members.end.min(enemies);
    }

    let boxed =
        |center: [f32; 3], size: [f32; 3]| Aabb::from_center(Vec3::from(center), Vec3::from(size));
    let peaceful = map.kind == MapKind::Lobby;
    let place = Place {
        terrain: map.terrain_data.clone().map(Arc::new),
        half: Some(Vec2::from(map.size) * 0.5),
        peaceful,
        open: true,
        camps,
        exits: map
            .exits
            .iter()
            .map(|e| Exit {
                bounds: boxed(e.pos, e.size),
                map: e.map.clone(),
                spawn: e.spawn.clone(),
            })
            .collect(),
        interacts: map
            .interactables
            .iter()
            .map(|i| Interact {
                pos: Vec3::from(i.pos),
                radius: i.radius,
                label: i.label.clone(),
                event: i.event.clone(),
            })
            .collect(),
        regions: map
            .regions
            .iter()
            .map(|r| Region {
                name: r.name.clone(),
                bounds: boxed(r.center, r.size),
                show_hands: r
                    .extra
                    .get("show_hands")
                    .and_then(serde_json::Value::as_bool)
                    == Some(true),
            })
            .collect(),
        missions: Vec::new(),
        pads: Vec::new(),
        raids: None,
        incidents: None,
        objective: String::from(if peaceful {
            "출격 콘솔에서 지역을 고른다"
        } else {
            "거점 제압"
        }),
    };
    Ok(Level {
        id: id.to_owned(),
        name: map.name.clone(),
        spawn: start.id.clone(),
        music: Music::of(id, None),
        spec,
        place,
        terrain: map.terrain.clone(),
    })
}

#[cfg(test)]
mod tests;
