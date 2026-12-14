//! 캐릭터 외형 (C3) — 종이 인형 카탈로그, 저장되는 외형, 커스터마이징 화면의 상태.
//!
//! # 어디서 오나
//!
//! 템플릿과 파츠는 `WorldCanvas/tools/paperdoll.py` 가 만든다. 공용 카탈로그(`catalog.ron`)가
//! 템플릿 목록과 색 묶음을, 템플릿 폴더의 `catalog.ron` 이 그 체형에 맞는 파츠(분류·색 묶음·장비 자리)를
//! 적는다. 이 모듈은 둘을 읽기만 한다.
//!
//! # 무엇을 저장하나
//!
//! [`Appearance`] 는 **템플릿 키 + 피부색 + (파츠 키, 색) 목록**이다. 색은 색 묶음의 번호가 아니라
//! 값으로 저장한다 — 생성기가 색 묶음을 고쳐도 저장한 캐릭터의 색이 바뀌지 않게.
//! 그리는 쪽은 [`Appearance::resolve`] 로 몸 시트 경로와 파츠([`PartRef`])를 얻는다.
//! 템플릿은 레벨 시점마다 다른 시트 폴더를 둘 수 있다(`views: {"Iso": "grim_iso"}`) — 같은 파츠 키로 찍은
//! 8방향판 같은 것. 외형(키·색)은 그대로이고 그 시점의 레벨에서만 그 폴더의 시트를 읽는다. 장비 외형과 합치는
//! 규칙은 템플릿 기본 파츠와 같다(`sprites::compose`) — 상의·신발·모자는 그 자리에 외형 장비를 입으면 빠진다.
//!
//! # 종족 특징
//!
//! 귀·뿔·꼬리·엄니(`feature`)는 고르지 않는다 — 그 템플릿에 있으면 늘 붙는다. 색은 색 묶음을 따른다:
//! 머리색 묶음이면 머리색, 피부 묶음이면 피부색, 그 밖(뿔)이면 「특징 색」 줄에서 고른다.
//!
//! 몸을 층으로 나눈 조각(`body_part` — 손·얼굴)도 늘 붙고 피부색을 따른다. 특징 문구에는 나오지 않는다.
//! 옆모습 손은 윗옷 앞, 얼굴은 옷깃 앞에 와야 해서 몸(층 0)과 따로 둔다 (`tools/sd_paperdoll.py`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use nexus_assets::{AnimState, SpriteAnimator};
use nexus_sim::EquipSlot;
use serde::{Deserialize, Serialize};

use crate::level::ViewMode;
use crate::sprites::PartRef;

/// 종이 인형 애셋 폴더 (작업 디렉터리 기준).
pub(crate) const CATALOG_DIR: &str = "assets/worldcanvas/paperdoll";

/// 3D 템플릿 카탈로그 폴더 (작업 디렉터리 기준) — 같은 형식, 파츠가 `<키>.glb` (`WorldCanvas/tools/iso_starters_3d.mjs`).
pub(crate) const MODEL_CATALOG_DIR: &str = "assets/models/starters";

/// 커스터마이징 화면에서 고르는 분류 — `(분류, 화면 이름, 비울 수 있나)`. 화면의 줄 순서다.
pub(crate) const CATEGORIES: [(&str, &str, bool); 11] = [
    // 오브젝트헤드 템플릿의 머리 사물 (등불·새장·종·촛대 …) — 그 템플릿에는 눈·입·머리카락이 없다
    ("head", "머리 사물", false),
    ("eyes", "눈", false),
    ("face", "입", false),
    ("hair", "머리", true),
    ("hair_back", "뒷머리", true),
    ("facial", "얼굴 꾸미기", true),
    ("top", "상의", true),
    ("bottom", "하의", true),
    ("shoes", "신발", true),
    ("hat", "모자", true),
    ("cape", "망토", true),
];

/// 화면 버튼 `Look(part: "…")` 이 가리킬 수 있는 이름 — 읽을 때 검사한다.
pub(crate) fn look_target_ok(name: &str) -> bool {
    matches!(name, "template" | "skin" | "random" | "feature_color")
        || CATEGORIES
            .iter()
            .any(|(c, ..)| name == *c || name.strip_suffix("_color").is_some_and(|base| base == *c))
}

// ─────────────────────────────────────────────────────────────────────────────
// 카탈로그
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogFile {
    version: u32,
    templates: Vec<String>,
    palettes: BTreeMap<String, PaletteFile>,
}

/// 색 묶음 하나 — `(이름, sRGB)`.
type PaletteFile = Vec<(String, (f32, f32, f32))>;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TemplateFile {
    version: u32,
    key: String,
    name: String,
    reference: String,
    body: String,
    parts: Vec<PartEntryFile>,
    /// 레벨 시점(`Iso` 등) → 같은 파츠 키의 시트가 있는 폴더 (공용 카탈로그 폴더 기준).
    #[serde(default)]
    views: BTreeMap<String, String>,
    /// 이 템플릿만의 색 묶음 — 공용 카탈로그의 같은 이름보다 먼저 (트롤·용인의 피부색).
    #[serde(default)]
    palettes: BTreeMap<String, PaletteFile>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PartEntryFile {
    key: String,
    name: String,
    category: String,
    palette: String,
    /// 색을 곱하는 파츠인가 — 입·주근깨·엄니는 그림 색 그대로다.
    tinted: bool,
    slot: Option<SlotName>,
}

/// 파츠가 빠지는 장비 자리 — 생성기는 옷·신발·모자에만 적는다.
#[derive(Clone, Copy, Debug, Deserialize)]
enum SlotName {
    Weapon,
    Head,
    Body,
    Hand,
    Shoes,
    Legs,
}

impl From<SlotName> for EquipSlot {
    fn from(s: SlotName) -> Self {
        match s {
            SlotName::Weapon => Self::Weapon,
            SlotName::Head => Self::Head,
            SlotName::Body => Self::Body,
            SlotName::Hand => Self::Hand,
            SlotName::Shoes => Self::Shoes,
            SlotName::Legs => Self::Legs,
        }
    }
}

/// 파츠 하나 — 카탈로그의 한 줄.
#[derive(Clone, Debug)]
pub(crate) struct PartEntry {
    pub(crate) key: String,
    pub(crate) name: String,
    pub(crate) category: String,
    pub(crate) palette: String,
    pub(crate) tinted: bool,
    pub(crate) slot: Option<EquipSlot>,
}

/// 템플릿 하나 — 체형과 그 체형에 맞는 파츠.
#[derive(Clone, Debug)]
pub(crate) struct TemplateEntry {
    pub(crate) key: String,
    pub(crate) name: String,
    pub(crate) reference: String,
    /// 시트 정의가 있는 폴더 (작업 디렉터리 기준, `/` 구분).
    dir: String,
    body: String,
    pub(crate) parts: Vec<PartEntry>,
    /// 시점 → 시트 폴더 (작업 디렉터리 기준).
    views: BTreeMap<String, String>,
    /// 이 템플릿만의 색 묶음.
    palettes: BTreeMap<String, Vec<(String, [f32; 4])>>,
    /// 3D 템플릿 — 몸·파츠가 `.glb` (같은 뼈대). 시점과 무관하게 같은 파일을 쓴다.
    pub(crate) mesh: bool,
}

impl TemplateEntry {
    fn sheet(&self, file: &str) -> String {
        format!("{}/{file}", self.dir)
    }

    /// 파츠 하나의 파일 — 시트 정의 또는 3D 모델.
    fn part_file(&self, view: ViewMode, key: &str) -> String {
        if self.mesh {
            self.sheet(&format!("{key}.glb"))
        } else {
            self.sheet_in(view, &format!("{key}.sheet.ron"))
        }
    }

    /// 그 시점의 레벨에서 읽을 시트 — 시점 폴더가 있으면 그쪽.
    fn sheet_in(&self, view: ViewMode, file: &str) -> String {
        match self.views.get(&format!("{view:?}")) {
            Some(dir) => format!("{dir}/{file}"),
            None => self.sheet(file),
        }
    }

    fn of(&self, category: &str) -> impl Iterator<Item = &PartEntry> {
        self.parts.iter().filter(move |p| p.category == category)
    }

    fn part(&self, key: &str) -> Option<&PartEntry> {
        self.parts.iter().find(|p| p.key == key)
    }
}

/// 읽은 카탈로그.
#[derive(Clone, Debug)]
pub(crate) struct Catalog {
    pub(crate) templates: Vec<TemplateEntry>,
    /// 색 묶음 — `(이름, sRGB)`.
    palettes: BTreeMap<String, Vec<(String, [f32; 4])>>,
}

impl Catalog {
    /// `root/CATALOG_DIR/catalog.ron` 과 템플릿 카탈로그들을 읽는다.
    ///
    /// # Errors
    /// 공용 카탈로그가 없거나 형식이 틀리면 오류 — 생성기를 돌리지 않은 작업 폴더다.
    /// 템플릿 하나가 깨졌으면 그 템플릿만 빼지 않고 **전체를 거절한다** — 고친 것이 조용히 빠지지 않게.
    pub(crate) fn load(root: &Path) -> Result<Self, String> {
        // 종이 인형(2D)과 3D 템플릿 카탈로그를 함께 읽는다. 둘 다 없으면 오류, 있는데 틀리면 오류.
        let sprite = Self::load_dir(root, CATALOG_DIR);
        let model = Self::load_dir(root, MODEL_CATALOG_DIR);
        let model_missing = !root.join(MODEL_CATALOG_DIR).join("catalog.ron").exists();
        match (sprite, model) {
            (Ok(mut a), Ok(b)) => {
                a.templates.extend(b.templates);
                for (k, v) in b.palettes {
                    a.palettes.entry(k).or_insert(v);
                }
                Ok(a)
            }
            (Ok(a), Err(_)) if model_missing => Ok(a),
            (Ok(_), Err(e)) => Err(e),
            (Err(_), Ok(b)) => Ok(b),
            (Err(e), Err(_)) => Err(e),
        }
    }

    /// 카탈로그 폴더 하나 (`base` 는 작업 디렉터리 기준).
    fn load_dir(root: &Path, base: &str) -> Result<Self, String> {
        let dir = root.join(base);
        let read =
            |p: &PathBuf| std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()));
        let path = dir.join("catalog.ron");
        let file: CatalogFile =
            ron::from_str(&read(&path)?).map_err(|e| format!("{}: {e}", path.display()))?;
        if file.version != 1 {
            return Err(format!(
                "{}: 형식 {} 은(는) 읽을 수 없음",
                path.display(),
                file.version
            ));
        }
        let colours = |v: PaletteFile| -> Vec<(String, [f32; 4])> {
            v.into_iter()
                .map(|(name, (r, g, b))| (name, [r, g, b, 1.0]))
                .collect()
        };
        let mut templates = Vec::new();
        for rel in &file.templates {
            let path = dir.join(rel);
            let t: TemplateFile =
                ron::from_str(&read(&path)?).map_err(|e| format!("{}: {e}", path.display()))?;
            if t.version != 1 {
                return Err(format!(
                    "{}: 형식 {} 은(는) 읽을 수 없음",
                    path.display(),
                    t.version
                ));
            }
            let folder = rel.rsplit_once('/').map_or("", |(d, _)| d);
            templates.push(TemplateEntry {
                key: t.key,
                name: t.name,
                reference: t.reference,
                dir: format!("{base}/{folder}"),
                mesh: t.body.ends_with(".glb"),
                body: t.body,
                views: t
                    .views
                    .into_iter()
                    .map(|(view, folder)| (view, format!("{base}/{folder}")))
                    .collect(),
                palettes: t
                    .palettes
                    .into_iter()
                    .map(|(k, v)| (k, colours(v)))
                    .collect(),
                parts: t
                    .parts
                    .into_iter()
                    .map(|p| PartEntry {
                        key: p.key,
                        name: p.name,
                        category: p.category,
                        palette: p.palette,
                        tinted: p.tinted,
                        slot: p.slot.map(EquipSlot::from),
                    })
                    .collect(),
            });
        }
        if templates.is_empty() {
            return Err(format!("{}: 템플릿이 없음", path.display()));
        }
        let palettes = file
            .palettes
            .into_iter()
            .map(|(k, v)| (k, colours(v)))
            .collect();
        Ok(Self {
            templates,
            palettes,
        })
    }

    /// 게임의 캐릭터 컨셉에 맞는 템플릿만 남긴다 (`data/project.ron` 의 `characters`).
    /// 맞는 템플릿이 하나도 없으면 **그대로 두고** `false` — 그 생성기를 돌리지 않은 작업 폴더다.
    pub(crate) fn keep_concept(&mut self, concept: crate::level::CharacterConcept) -> bool {
        use crate::level::CharacterConcept;
        let keep = |t: &TemplateEntry| match concept {
            CharacterConcept::Any => true,
            CharacterConcept::ObjectHead => t.of("head").next().is_some(),
        };
        if !self.templates.iter().any(keep) {
            return false;
        }
        self.templates.retain(keep);
        true
    }

    /// 종족에 맞는 템플릿만 남긴다 — 템플릿 키 목록이 있으면 그 키들, 없으면 체형(`concept`).
    /// 둘 다 비었거나 맞는 템플릿이 하나도 없으면 **그대로 두고** `false` — 그 종족의 외형 애셋이
    /// 아직 없다 (부르는 쪽이 캐릭터 만들기를 건너뛰고 액터 기본 그림으로 시작한다).
    pub(crate) fn keep_race(
        &mut self,
        templates: &[String],
        concept: Option<crate::level::CharacterConcept>,
    ) -> bool {
        if templates.is_empty() {
            return concept.is_some_and(|c| self.keep_concept(c));
        }
        let keep = |t: &TemplateEntry| templates.contains(&t.key);
        if !self.templates.iter().any(keep) {
            return false;
        }
        self.templates.retain(keep);
        true
    }

    fn template(&self, key: &str) -> Option<&TemplateEntry> {
        self.templates.iter().find(|t| t.key == key)
    }

    fn palette(&self, name: &str) -> &[(String, [f32; 4])] {
        self.palettes.get(name).map_or(&[][..], Vec::as_slice)
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 저장되는 외형
// ─────────────────────────────────────────────────────────────────────────────

/// 캐릭터 하나의 외형 — 저장 파일의 `appearance`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Appearance {
    /// 템플릿 키 (`sd_elf`).
    pub(crate) template: String,
    /// 몸에 곱할 색 (sRGB).
    pub(crate) skin: (f32, f32, f32),
    /// 겹칠 파츠 `(파츠 키, sRGB)` — 종족 특징까지 들어 있다. 순서는 의미가 없다(앞뒤는 시트가 정한다).
    pub(crate) parts: Vec<(String, (f32, f32, f32))>,
}

/// 그릴 준비가 된 외형 — 시트 경로와 색.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ResolvedLook {
    pub(crate) body: String,
    pub(crate) skin: [f32; 4],
    pub(crate) parts: Vec<PartRef>,
    /// 이 캐릭터의 종족 — 입은 장비의 종족 전용 파츠(`race`)를 고른다. 외형 파일에는 없고 그리는 쪽이 채운다.
    pub(crate) race: Option<u32>,
}

impl ResolvedLook {
    /// 올려야 할 시트 경로 전부 — 몸과 파츠.
    pub(crate) fn sheet_paths(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.body.as_str()).chain(self.parts.iter().map(|p| p.sheet.as_str()))
    }
}

fn rgba((r, g, b): (f32, f32, f32)) -> [f32; 4] {
    [r, g, b, 1.0]
}

fn rgb(c: [f32; 4]) -> (f32, f32, f32) {
    (c[0], c[1], c[2])
}

impl Appearance {
    /// 카탈로그로 시트 경로를 푼다. 템플릿이 없으면 `None`(기본 액터 그림으로 그린다),
    /// 카탈로그에 없는 파츠는 건너뛴다 — 생성기에서 파츠를 지워도 이어 하기가 막히지 않게.
    pub(crate) fn resolve(&self, catalog: &Catalog, view: ViewMode) -> Option<ResolvedLook> {
        let t = catalog.template(&self.template)?;
        let parts = self
            .parts
            .iter()
            .filter_map(|(key, colour)| {
                let p = t.part(key)?;
                Some(PartRef {
                    sheet: t.part_file(view, key),
                    // 컬러 그림에 색을 곱하면 물든다 — 색 그대로인 파츠는 곱하지 않는다.
                    tint: if p.tinted {
                        rgba(*colour)
                    } else {
                        crate::sprites::NO_TINT
                    },
                    slot: p.slot,
                    race: None,
                })
            })
            .collect();
        Some(ResolvedLook {
            body: if t.mesh {
                t.sheet(&t.body)
            } else {
                t.sheet_in(view, &t.body)
            },
            skin: rgba(self.skin),
            parts,
            race: None,
        })
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 커스터마이징 화면의 상태
// ─────────────────────────────────────────────────────────────────────────────

/// 고르는 중인 외형. 화면 버튼(`Look`)이 한 칸씩 넘기고, 시작하면 [`Appearance`] 가 된다.
#[derive(Debug)]
pub(crate) struct Creator {
    catalog: Catalog,
    template: usize,
    skin: usize,
    /// 분류 → 고른 파츠 키 (`None` = 없음). 키로 들고 있어야 템플릿을 바꿔도 같은 머리 모양이 남는다.
    pick: BTreeMap<&'static str, Option<String>>,
    /// 분류 → 색 묶음 안의 번호. `feature` 는 종족 특징(뿔) 색.
    colour: BTreeMap<&'static str, usize>,
    /// 미리보기 재생기 — 제자리 걷기.
    pub(crate) animator: SpriteAnimator,
    /// 무작위 고르기 상태 (SplitMix64).
    seed: u64,
    /// 게임이 시작할 레벨의 시점 — 미리보기를 그 시점의 시트로 그린다.
    pub(crate) view: ViewMode,
    /// 새 게임에서 고른 종족 — 미리보기에 종족 전용 장비 파츠를 고를 때 (지금은 맨몸이라 쓰이지 않는다).
    pub(crate) race: Option<u32>,
}

/// 처음 고른 차림 — 무엇이든 보이도록 흔한 것으로.
const DEFAULTS: [(&str, &str); 6] = [
    ("eyes", "eyes_round"),
    ("face", "face_smile"),
    ("hair", "hair_short"),
    ("top", "top_tunic"),
    ("bottom", "bottom_pants"),
    ("shoes", "shoes_boots"),
];

/// 처음 고른 색 — 색 묶음의 이름. 없는 이름이면 첫 색.
const DEFAULT_COLOURS: [(&str, &str); 6] = [
    ("eyes", "갈색"),
    ("hair", "갈색"),
    ("top", "파랑"),
    ("bottom", "갈색"),
    ("shoes", "검정"),
    ("cape", "빨강"),
];

impl Creator {
    pub(crate) fn new(catalog: Catalog, seed: u64) -> Self {
        let mut pick = BTreeMap::new();
        for (cat, ..) in CATEGORIES {
            let default = DEFAULTS
                .iter()
                .find(|(c, _)| *c == cat)
                .map(|(_, k)| (*k).to_owned());
            pick.insert(cat, default);
        }
        // 처음 색 — 모험가 차림(갈색 머리·파란 튜닉·갈색 바지·짙은 부츠). 색 묶음의 번호다.
        let mut colour: BTreeMap<&'static str, usize> = BTreeMap::new();
        for (cat, ..) in CATEGORIES {
            colour.insert(cat, 0);
        }
        for (cat, name) in DEFAULT_COLOURS {
            if let Some(i) = catalog
                .templates
                .first()
                .and_then(|t| t.of(cat).next())
                .and_then(|p| {
                    catalog
                        .palette(&p.palette)
                        .iter()
                        .position(|(n, _)| n == name)
                })
            {
                colour.insert(cat, i);
            }
        }
        colour.insert("feature", 0);
        let mut animator = SpriteAnimator::default();
        animator.set_state(AnimState::Walk);
        Self {
            catalog,
            template: 0,
            skin: 1,
            pick,
            colour,
            animator,
            seed,
            view: ViewMode::default(),
            race: None,
        }
    }

    fn template(&self) -> &TemplateEntry {
        &self.catalog.templates[self.template]
    }

    /// 이 분류에서 실제로 입는 파츠 키.
    ///
    /// - 고른 것이 이 템플릿에 있으면 그것.
    /// - 고른 것이 이 템플릿에 없으면(다른 템플릿에서 고른 것·처음 기본값) 그 분류의 첫 파츠 —
    ///   템플릿마다 파츠가 다르다(사람의 튜닉, 트롤의 가죽끈). 그 분류가 없는 템플릿이면 없음.
    /// - "없음" 을 골랐으면 비울 수 있는 분류는 없음, 비울 수 없는 분류는 첫 파츠.
    fn picked_key(&self, cat: &str, optional: bool) -> Option<String> {
        let t = self.template();
        let first = || t.of(cat).next().map(|p| p.key.clone());
        match self.pick.get(cat).cloned().flatten() {
            Some(k) if t.part(&k).is_some() => Some(k),
            Some(_) => first(),
            None if !optional => first(),
            None => None,
        }
    }

    /// 고른 템플릿이 3D 인가 — 미리보기를 메쉬로 그린다.
    pub(crate) fn is_mesh(&self) -> bool {
        self.template().mesh
    }

    /// 색 묶음 — 고른 템플릿의 것이 먼저, 없으면 공용 (트롤·용인은 피부색 묶음이 따로다).
    fn pal(&self, name: &str) -> &[(String, [f32; 4])] {
        match self.template().palettes.get(name) {
            Some(p) => p,
            None => self.catalog.palette(name),
        }
    }

    /// 고른 피부색 — 템플릿을 바꿔 묶음 길이가 달라져도 감싼다.
    fn skin_colour(&self) -> Option<&(String, [f32; 4])> {
        let pal = self.pal("skin");
        pal.get(self.skin % pal.len().max(1))
    }

    /// 고른 템플릿에 파츠가 하나도 없는 분류 (종족 특징 `feature` 포함) — 그 줄은 화면에서 숨긴다.
    pub(crate) fn absent_categories(&self) -> Vec<String> {
        let t = self.template();
        CATEGORIES
            .iter()
            .map(|(c, ..)| *c)
            .chain(["feature"])
            .filter(|c| t.of(c).next().is_none())
            .map(str::to_owned)
            .collect()
    }

    /// 버튼 하나 — `what` 을 `step` 칸 넘긴다 ([`look_target_ok`] 의 이름).
    pub(crate) fn step(&mut self, what: &str, step: i32) {
        match what {
            "template" => {
                self.template = wrap(self.template, step, self.catalog.templates.len());
            }
            "skin" => {
                let n = self.pal("skin").len();
                self.skin = wrap(self.skin, step, n);
            }
            "random" => self.randomize(),
            "feature_color" => {
                let n = self.catalog.palette("horn").len();
                let c = self.colour.entry("feature").or_default();
                *c = wrap(*c, step, n);
            }
            _ => {
                if let Some(cat) = what.strip_suffix("_color").and_then(category) {
                    let n = self.palette_of(cat).len();
                    let c = self.colour.entry(cat).or_default();
                    *c = wrap(*c, step, n);
                } else if let Some(cat) = category(what) {
                    self.step_part(cat, step);
                }
            }
        }
    }

    /// 분류의 파츠를 넘긴다 — 비울 수 있는 분류는 "없음" 이 한 칸이다.
    fn step_part(&mut self, cat: &'static str, step: i32) {
        let optional = CATEGORIES.iter().any(|(c, _, o)| *c == cat && *o);
        let keys: Vec<Option<String>> = optional
            .then_some(None)
            .into_iter()
            .chain(self.template().of(cat).map(|p| Some(p.key.clone())))
            .collect();
        if keys.is_empty() {
            return;
        }
        let now = self.pick.get(cat).cloned().flatten();
        let at = keys.iter().position(|k| *k == now).unwrap_or(0);
        self.pick
            .insert(cat, keys[wrap(at, step, keys.len())].clone());
    }

    /// 그 분류가 쓰는 색 묶음 — 템플릿 카탈로그의 첫 파츠를 따른다.
    fn palette_of(&self, cat: &str) -> &[(String, [f32; 4])] {
        let name = self
            .template()
            .of(cat)
            .next()
            .map_or("cloth", |p| p.palette.as_str());
        self.pal(name)
    }

    fn colour_of(&self, cat: &str) -> Option<&(String, [f32; 4])> {
        // 뒷머리는 머리색을 따른다 — 따로 고르면 앞뒤가 어긋나기 쉽다.
        let cat = if cat == "hair_back" { "hair" } else { cat };
        let pal = self.palette_of(cat);
        let i = self.colour.get(cat).copied().unwrap_or(0);
        pal.get(i % pal.len().max(1))
    }

    fn next_random(&mut self, n: usize) -> usize {
        // SplitMix64 — 시뮬레이션과 같은 생성기. 결정적일 필요는 없지만 의존성을 늘리지 않는다.
        self.seed = self.seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        if n == 0 { 0 } else { (z % n as u64) as usize }
    }

    /// 템플릿은 그대로 두고 피부·파츠·색을 무작위로.
    fn randomize(&mut self) {
        let skins = self.pal("skin").len();
        self.skin = self.next_random(skins);
        for (cat, ..) in CATEGORIES {
            let n = self.template().of(cat).count() + 1;
            let roll = self.next_random(n);
            // 눈·입은 늘 있고, 상의·하의는 대체로 입힌다 — 맨몸이 너무 자주 나오지 않게.
            let pick = match (cat, roll) {
                ("head" | "eyes" | "face", r) => r.max(1),
                ("top" | "bottom" | "shoes", 0) => 1,
                (_, r) => r,
            };
            let key = pick
                .checked_sub(1)
                .and_then(|i| self.template().of(cat).nth(i).map(|p| p.key.clone()));
            self.pick.insert(cat, key);
            let colours = self.palette_of(cat).len();
            let c = self.next_random(colours);
            self.colour.insert(cat, c);
        }
        let horns = self.catalog.palette("horn").len();
        let c = self.next_random(horns);
        self.colour.insert("feature", c);
        // 뒷머리는 앞머리와 짝일 때 자연스럽다 — 긴 머리·포니테일·트윈테일이면 맞춰 준다.
        if let Some(Some(hair)) = self.pick.get("hair").cloned() {
            let back = hair.replace("hair_", "hairback_");
            if self.template().part(&back).is_some() {
                self.pick.insert("hair_back", Some(back));
            }
        }
    }

    /// 지금 고른 외형.
    pub(crate) fn appearance(&self) -> Appearance {
        let t = self.template();
        let skin = self.skin_colour().map_or([1.0; 4], |(_, c)| *c);
        let mut parts = Vec::new();
        for (cat, _, optional) in CATEGORIES {
            let Some(key) = self.picked_key(cat, optional) else {
                continue;
            };
            let colour = self.colour_of(cat).map_or([1.0; 4], |(_, c)| *c);
            parts.push((key, rgb(colour)));
        }
        // 종족 특징 — 늘 붙는다. 색은 색 묶음을 따른다.
        let hair = self.colour_of("hair").map_or([1.0; 4], |(_, c)| *c);
        let horn = self
            .catalog
            .palette("horn")
            .get(self.colour.get("feature").copied().unwrap_or(0))
            .map_or([1.0; 4], |(_, c)| *c);
        for p in t.of("body_part").chain(t.of("feature")) {
            let colour = match p.palette.as_str() {
                "hair" => hair,
                "skin" => skin,
                _ => horn,
            };
            parts.push((p.key.clone(), rgb(colour)));
        }
        Appearance {
            template: t.key.clone(),
            skin: rgb(skin),
            parts,
        }
    }

    pub(crate) fn resolved(&self) -> Option<ResolvedLook> {
        let mut look = self.appearance().resolve(&self.catalog, self.view)?;
        look.race = self.race;
        Some(look)
    }

    /// 화면 문구 `{look_*}` 의 값 — `(이름, 글)`.
    pub(crate) fn texts(&self) -> Vec<(String, String)> {
        let t = self.template();
        let mut out = vec![
            (String::from("look_template"), t.name.clone()),
            (String::from("look_reference"), t.reference.clone()),
            (
                String::from("look_skin"),
                self.skin_colour()
                    .map_or_else(String::new, |(n, _)| n.clone()),
            ),
        ];
        for (cat, _, optional) in CATEGORIES {
            // appearance 와 같은 규칙으로 고른 파츠의 이름
            let name = match self.picked_key(cat, optional) {
                Some(key) => t.part(&key).map_or_else(String::new, |p| short(&p.name)),
                None if t.of(cat).next().is_none() => String::from("—"),
                None => String::from("없음"),
            };
            out.push((format!("look_{cat}"), name));
            let colour = self
                .colour_of(cat)
                .map_or_else(String::new, |(n, _)| n.clone());
            out.push((format!("look_{cat}_color"), colour));
        }
        let horn = self
            .catalog
            .palette("horn")
            .get(self.colour.get("feature").copied().unwrap_or(0))
            .map_or_else(String::new, |(n, _)| n.clone());
        let has_feature = t.of("feature").next().is_some();
        out.push((
            String::from("look_feature"),
            if has_feature {
                t.of("feature")
                    .map(|p| p.name.clone())
                    .collect::<Vec<_>>()
                    .join(" · ")
            } else {
                String::from("없음")
            },
        ));
        out.push((String::from("look_feature_color"), horn));
        out
    }
}

/// 캐릭터 만들기 화면의 줄 이름(`eyes_prev`·`hair_back_label`·`feature_color`)이 가리키는 분류 —
/// 가장 긴 분류 이름이 앞에 오는 것 (`hair_back_…` 은 `hair` 가 아니라 `hair_back`). 분류가 아니면 `None`.
pub(crate) fn row_category(id: &str) -> Option<&'static str> {
    CATEGORIES
        .iter()
        .map(|(c, ..)| *c)
        .chain(["feature"])
        .filter(|c| id.strip_prefix(c).is_some_and(|rest| rest.starts_with('_')))
        .max_by_key(|c| c.len())
}

/// `눈 — 동그란` → `동그란`. 화면 칸이 좁다.
fn short(name: &str) -> String {
    name.split_once(" — ").map_or(name, |(_, s)| s).to_owned()
}

fn category(name: &str) -> Option<&'static str> {
    CATEGORIES.iter().map(|(c, ..)| *c).find(|c| *c == name)
}

fn wrap(at: usize, step: i32, n: usize) -> usize {
    if n == 0 {
        return 0;
    }
    let n = n as i64;
    ((at as i64 + i64::from(step)).rem_euclid(n)) as usize
}

/// 화면 문구 이름 전부 — `screen::PLACEHOLDERS` 와 맞춘다.
pub(crate) fn placeholder_names() -> Vec<String> {
    let mut out = vec![
        String::from("look_template"),
        String::from("look_reference"),
        String::from("look_skin"),
        String::from("look_feature"),
        String::from("look_feature_color"),
    ];
    for (cat, ..) in CATEGORIES {
        out.push(format!("look_{cat}"));
        out.push(format!("look_{cat}_color"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> Option<Catalog> {
        Catalog::load(&crate::fixture::root()).ok()
    }

    /// 손으로 만든 카탈로그 — 생성기 결과(애셋)가 없어도 규칙을 본다.
    fn tiny_catalog(templates: &[(&str, &[&str])]) -> Catalog {
        Catalog {
            templates: templates
                .iter()
                .map(|(key, cats)| TemplateEntry {
                    key: (*key).to_owned(),
                    name: (*key).to_owned(),
                    reference: String::new(),
                    dir: String::new(),
                    body: String::new(),
                    views: BTreeMap::new(),
                    palettes: BTreeMap::new(),
                    mesh: false,
                    parts: cats
                        .iter()
                        .map(|c| PartEntry {
                            key: format!("{c}_1"),
                            name: (*c).to_owned(),
                            category: (*c).to_owned(),
                            palette: String::new(),
                            tinted: false,
                            slot: None,
                        })
                        .collect(),
                })
                .collect(),
            palettes: BTreeMap::new(),
        }
    }

    #[test]
    fn the_3d_starter_templates_customize_with_their_own_skin_colours() {
        // WorldCanvas 생성기 결과 (assets/models → WorldCanvas/models) — 없으면 건너뛴다
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        if !root.join(MODEL_CATALOG_DIR).join("catalog.ron").exists() {
            return;
        }
        let mut catalog = Catalog::load(&root).expect("카탈로그");
        assert!(catalog.keep_race(&[String::from("starter_troll")], None));
        let mut c = Creator::new(catalog, 7);
        assert!(c.is_mesh());
        // 트롤 피부색은 템플릿의 묶음 — 다섯 칸을 돌면 제자리
        let first = c.texts();
        for _ in 0..5 {
            c.step("skin", 1);
        }
        assert_eq!(c.texts(), first);
        c.step("skin", 1);
        assert_ne!(c.texts(), first, "다른 피부색");
        // 머리 모양을 넘기면 다음 파츠, 비울 수도 있다
        c.step("hair", 1);
        let look = c.resolved().expect("외형");
        assert!(
            look.body.ends_with("starters/troll/body.glb"),
            "{}",
            look.body
        );
        assert!(look.parts.iter().all(|p| p.sheet.ends_with(".glb")));
        assert!(
            look.parts.iter().any(|p| p.sheet.ends_with("feature.glb")),
            "엄니는 늘 붙는다"
        );
        assert_ne!(look.skin, [1.0; 4], "피부색이 몸에 곱해진다");
        // 옷 색 — 상의를 고르고 색을 넘기면 그 파츠의 색이 바뀐다 (트롤 템플릿의 옷 색 묶음)
        let top = |l: &ResolvedLook| {
            l.parts
                .iter()
                .find(|p| p.sheet.contains("/top_"))
                .map(|p| p.tint)
        };
        let before = top(&look).expect("상의");
        c.step("top_color", 1);
        let after = top(&c.resolved().unwrap()).unwrap();
        assert_ne!(before, after, "상의 색이 바뀐다");
    }

    #[test]
    fn a_race_keeps_its_templates_or_says_it_has_none() {
        use crate::level::CharacterConcept;
        let all = [
            ("sd_human", &["eyes", "face", "hair"][..]),
            ("sd_orc", &["eyes", "face"][..]),
            ("grim", &["head", "top"][..]),
        ];
        let keys = |c: &Catalog| {
            c.templates
                .iter()
                .map(|t| t.key.clone())
                .collect::<Vec<_>>()
        };
        // 정령 — 체형으로 (머리 사물 템플릿).
        let mut cat = tiny_catalog(&all);
        assert!(cat.keep_race(&[], Some(CharacterConcept::ObjectHead)));
        assert_eq!(keys(&cat), ["grim"]);
        // 키 목록이 이긴다.
        let mut cat = tiny_catalog(&all);
        assert!(cat.keep_race(
            &[String::from("sd_orc")],
            Some(CharacterConcept::ObjectHead)
        ));
        assert_eq!(keys(&cat), ["sd_orc"]);
        // 외형 애셋이 아직 없는 종족 — 둘 다 비었거나 맞는 키가 없으면 그대로 두고 `false`.
        let mut cat = tiny_catalog(&all);
        assert!(!cat.keep_race(&[], None));
        assert!(!cat.keep_race(&[String::from("dragonkin")], None));
        assert_eq!(cat.templates.len(), 3);
    }

    #[test]
    fn the_object_head_concept_keeps_only_object_head_templates() {
        use crate::level::CharacterConcept;
        let both = [
            ("sd_human", &["eyes", "face", "hair"][..]),
            ("grim", &["head", "top"][..]),
        ];
        let mut cat = tiny_catalog(&both);
        assert!(cat.keep_concept(CharacterConcept::ObjectHead));
        let keys: Vec<_> = cat.templates.iter().map(|t| t.key.as_str()).collect();
        assert_eq!(keys, ["grim"]);

        let mut cat = tiny_catalog(&both);
        assert!(cat.keep_concept(CharacterConcept::Any));
        assert_eq!(cat.templates.len(), 2);

        // 오브젝트헤드 템플릿이 없는 작업 폴더 — 비우지 않고 알린다.
        let mut cat = tiny_catalog(&both[..1]);
        assert!(!cat.keep_concept(CharacterConcept::ObjectHead));
        assert_eq!(cat.templates.len(), 1);
    }

    #[test]
    fn a_view_folder_replaces_the_sheets_only_in_that_view() {
        let mut cat = tiny_catalog(&[("grim", &["head"][..])]);
        let t = &mut cat.templates[0];
        t.dir = "pd/grim".into();
        t.body = "body.sheet.ron".into();
        t.views.insert("Iso".into(), "pd/grim_iso".into());
        let look = Appearance {
            template: "grim".into(),
            skin: (1.0, 1.0, 1.0),
            parts: vec![("head_1".into(), (1.0, 1.0, 1.0))],
        };
        let side = look.resolve(&cat, ViewMode::Side).unwrap();
        assert_eq!(side.body, "pd/grim/body.sheet.ron");
        assert_eq!(side.parts[0].sheet, "pd/grim/head_1.sheet.ron");
        let iso = look.resolve(&cat, ViewMode::Iso).unwrap();
        assert_eq!(iso.body, "pd/grim_iso/body.sheet.ron");
        assert_eq!(iso.parts[0].sheet, "pd/grim_iso/head_1.sheet.ron");
    }

    #[test]
    fn stepping_wraps_and_optional_categories_have_a_none() {
        assert_eq!(wrap(0, -1, 3), 2);
        assert_eq!(wrap(2, 1, 3), 0);
        // 카탈로그는 생성기 결과(추적하지 않는 애셋)다 — 없으면 규칙만 본다.
        let Some(cat) = catalog() else { return };
        let mut c = Creator::new(cat, 1);
        assert_eq!(c.appearance().template, "sd_human");
        // 모자는 처음에 없다 → 한 칸 넘기면 첫 모자 → 거꾸로 두 칸이면 다시 없음 앞의 마지막 모자.
        c.step("hat", 1);
        assert!(
            c.appearance()
                .parts
                .iter()
                .any(|(k, _)| k.starts_with("hat_"))
        );
        c.step("hat", -1);
        assert!(
            !c.appearance()
                .parts
                .iter()
                .any(|(k, _)| k.starts_with("hat_"))
        );
        // 눈은 비울 수 없다.
        for _ in 0..12 {
            c.step("eyes", 1);
            assert!(
                c.appearance()
                    .parts
                    .iter()
                    .any(|(k, _)| k.starts_with("eyes_"))
            );
        }
    }

    #[test]
    fn templates_keep_the_same_picks_and_add_their_features() {
        let Some(cat) = catalog() else { return };
        let mut c = Creator::new(cat.clone(), 1);
        c.step("hair", 3);
        let hair = c.appearance().parts[2].0.clone();
        // 수인 템플릿 — 같은 머리 + 고양이 귀·꼬리가 저절로 붙는다.
        while c.appearance().template != "sd_beast" {
            c.step("template", 1);
        }
        let look = c.appearance();
        assert!(
            look.parts.iter().any(|(k, _)| *k == hair),
            "머리 모양이 남는다"
        );
        assert!(look.parts.iter().any(|(k, _)| k == "ears_cat"));
        assert!(look.parts.iter().any(|(k, _)| k == "tail_cat"));

        // 저장 모양을 지나도 같다. 풀면 모든 파츠가 그 템플릿 폴더의 시트다.
        let text = ron::to_string(&look).unwrap();
        let back: Appearance = ron::from_str(&text).unwrap();
        assert_eq!(back, look);
        let resolved = back.resolve(&cat, ViewMode::Quarter).unwrap();
        assert!(resolved.body.ends_with("sd_beast/body.sheet.ron"));
        assert_eq!(resolved.parts.len(), look.parts.len());
        assert!(
            resolved
                .parts
                .iter()
                .all(|p| p.sheet.contains("/sd_beast/"))
        );
        // 상의는 몸 자리 — 갑옷을 입으면 빠진다.
        let top = resolved
            .parts
            .iter()
            .find(|p| p.sheet.contains("top_"))
            .unwrap();
        assert_eq!(top.slot, Some(EquipSlot::Body));
    }

    #[test]
    fn random_looks_always_have_a_face_and_clothes() {
        let Some(cat) = catalog() else { return };
        let mut c = Creator::new(cat, 7);
        for _ in 0..40 {
            c.step("random", 0);
            let look = c.appearance();
            let has = |p: &str| look.parts.iter().any(|(k, _)| k.starts_with(p));
            assert!(
                has("eyes_") && has("face_") && has("top_") && has("bottom_"),
                "{look:?}"
            );
        }
    }

    #[test]
    fn object_head_templates_always_wear_a_head_and_no_face() {
        let Some(cat) = catalog() else { return };
        if !cat.templates.iter().any(|t| t.key == "grim") {
            return; // grim 생성기를 돌리지 않은 작업 폴더
        }
        let mut c = Creator::new(cat, 3);
        while c.appearance().template != "grim" {
            c.step("template", 1);
        }
        let heads = |c: &Creator| {
            c.appearance()
                .parts
                .iter()
                .filter(|(k, _)| k.starts_with("head_"))
                .count()
        };
        // 고르지 않아도 첫 머리 사물 — 머리는 비울 수 없다. 눈·입·머리카락은 이 템플릿에 없다.
        assert_eq!(heads(&c), 1);
        let first = c.appearance().parts.clone();
        assert!(
            first.iter().all(|(k, _)| k.starts_with("head_")),
            "{first:?}"
        );
        c.step("head", 1);
        assert_eq!(heads(&c), 1);
        assert_ne!(c.appearance().parts, first, "다음 머리 사물로");
        for _ in 0..10 {
            c.step("random", 0);
            assert_eq!(heads(&c), 1);
        }
    }

    #[test]
    fn row_names_map_to_the_longest_category() {
        assert_eq!(row_category("hair_back_label"), Some("hair_back"));
        assert_eq!(row_category("hair_prev"), Some("hair"));
        assert_eq!(row_category("eyes_color_next"), Some("eyes"));
        assert_eq!(row_category("feature_value"), Some("feature"));
        assert_eq!(row_category("head_next"), Some("head"));
        assert_eq!(row_category("skin_label"), None);
        assert_eq!(row_category("random"), None);
        assert_eq!(
            row_category("hairdo"),
            None,
            "밑줄 없이 이어지면 분류가 아니다"
        );
    }

    #[test]
    fn look_targets_cover_every_row() {
        for (cat, ..) in CATEGORIES {
            assert!(look_target_ok(cat));
            assert!(look_target_ok(&format!("{cat}_color")));
        }
        assert!(look_target_ok("template") && look_target_ok("random"));
        assert!(!look_target_ok("hat_colour") && !look_target_ok("weapon"));
        assert_eq!(placeholder_names().len(), 5 + CATEGORIES.len() * 2);
    }
}
