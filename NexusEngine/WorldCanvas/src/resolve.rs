//! 문서 → 픽셀. 바탕을 따라 올라가 연산을 차례로 적용한다.
//!
//! 한 번 계산한 그림은 캐시한다 — 걷기 프레임 여럿이 같은 바탕을 쓰는 게 보통이다.
//! 바탕·스탬프가 돌고 돌면(`a = b`, `b = a`) 오류로 끊는다.

use std::collections::{HashMap, HashSet};

use crate::bitmap::Bitmap;
use crate::doc::{Document, ImageKind, Op};
use crate::error::{Error, Result};

#[derive(Debug)]
pub struct Resolver<'a> {
    doc: &'a Document,
    done: HashMap<String, Bitmap>,
    /// 지금 계산 중인 이름들 — 순환 검출용 경로.
    stack: Vec<String>,
    /// 반투명 팔레트 문자 — `stamp` 가 빈 자리에만 얹는다.
    soft: Vec<u8>,
}

impl<'a> Resolver<'a> {
    #[must_use]
    pub fn new(doc: &'a Document) -> Self {
        let soft = doc
            .palette
            .iter()
            .filter(|(_, c)| (1..0xFF).contains(&c.0[3]))
            .map(|(k, _)| k)
            .collect();
        Self {
            doc,
            done: HashMap::new(),
            stack: Vec::new(),
            soft,
        }
    }

    /// 문서의 모든 그림을 병렬로 계산한다 (의존 부품·바탕을 먼저 푼 뒤 독립 프레임들을 멀티스레드로 렌더).
    pub fn resolve_all_parallel(doc: &'a Document) -> Result<HashMap<String, Bitmap>> {
        fn collect_deps<'b>(ops: &'b [crate::doc::OpAt], deps: &mut HashSet<&'b str>) {
            for at in ops {
                match &at.op {
                    Op::Stamp { name, .. }
                    | Op::StampRot { name, .. }
                    | Op::Pattern { name, .. } => {
                        deps.insert(name.as_str());
                    }
                    Op::Model(m) => {
                        for d in &m.decals {
                            deps.insert(d.part.as_str());
                        }
                    }
                    Op::Mask { ops, .. } => collect_deps(ops, deps),
                    _ => {}
                }
            }
        }

        let mut prereqs: HashSet<&str> = HashSet::new();
        for img in &doc.images {
            if img.kind == ImageKind::Part {
                prereqs.insert(img.name.as_str());
            }
            if let Some(base) = &img.base {
                prereqs.insert(base.as_str());
            }
            collect_deps(&img.ops, &mut prereqs);
        }

        // 1단계: 부품·바탕·스탬프 대상 등 선행 그림을 순차 계산 (순환 참조·오류 검출 보존).
        let mut base_resolver = Self::new(doc);
        for img in &doc.images {
            if prereqs.contains(img.name.as_str()) {
                base_resolver.get(&img.name)?;
            }
        }

        let remaining: Vec<&str> = doc
            .images
            .iter()
            .filter(|img| !base_resolver.done.contains_key(&img.name))
            .map(|img| img.name.as_str())
            .collect();

        if remaining.len() <= 2 {
            for name in remaining {
                base_resolver.get(name)?;
            }
            return Ok(base_resolver.done);
        }

        // 2단계: 남은 독립 프레임들을 가용 CPU 스레드 수만큼 병렬 렌더.
        let threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .min(remaining.len())
            .max(1);
        let chunk_size = remaining.len().div_ceil(threads);
        let shared = &base_resolver.done;
        let soft = &base_resolver.soft;

        let mut merged = base_resolver.done.clone();
        let results: Vec<Result<Vec<(String, Bitmap)>>> = std::thread::scope(|s| {
            let mut handles = Vec::with_capacity(threads);
            for chunk in remaining.chunks(chunk_size) {
                handles.push(s.spawn(move || {
                    let mut local = Self {
                        doc,
                        done: shared.clone(),
                        stack: Vec::new(),
                        soft: soft.clone(),
                    };
                    let mut out = Vec::with_capacity(chunk.len());
                    for &name in chunk {
                        let bm = local.get(name)?;
                        out.push((name.to_owned(), bm));
                    }
                    Ok(out)
                }));
            }
            handles
                .into_iter()
                .map(|h| h.join().expect("worker panicked"))
                .collect()
        });

        for res in results {
            for (name, bm) in res? {
                merged.insert(name, bm);
            }
        }
        Ok(merged)
    }

    /// 이름의 최종 그림.
    pub fn get(&mut self, name: &str) -> Result<Bitmap> {
        if let Some(b) = self.done.get(name) {
            return Ok(b.clone());
        }
        let doc = self.doc;
        let def = doc
            .image(name)
            .ok_or_else(|| Error::new(format!("`{name}` 이(가) 없음")))?;
        if self.stack.iter().any(|s| s == name) {
            let mut path = self.stack.clone();
            path.push(name.to_owned());
            return Err(Error::at(
                def.line,
                format!("순환 참조: {}", path.join(" → ")),
            ));
        }
        self.stack.push(name.to_owned());

        let result = (|| {
            let mut bm = match &def.base {
                Some(base) => self.get(base)?,
                None => Bitmap::new(def.size.0, def.size.1),
            };
            for at in &def.ops {
                self.apply(&mut bm, &at.op)
                    .map_err(|e| Error::at(at.line, format!("{name}: {}", e.msg)))?;
            }
            Ok(bm)
        })();

        self.stack.pop();
        let bm = result?;
        self.done.insert(name.to_owned(), bm.clone());
        Ok(bm)
    }

    fn ramp(&self, name: &str) -> Result<Vec<u8>> {
        self.doc
            .ramp(name)
            .map(|r| r.keys.clone())
            .ok_or_else(|| Error::new(format!("램프 `{name}` 이(가) 없음")))
    }

    fn apply(&mut self, bm: &mut Bitmap, op: &Op) -> Result<()> {
        match op {
            Op::Grid(rows) => bm.patch(0, 0, rows),
            Op::Patch { x, y, rows } => bm.patch(*x, *y, rows),
            Op::Px { x, y, c } => bm.set(*x, *y, *c),
            Op::Rect { x, y, w, h, c } => bm.rect(*x, *y, *w, *h, *c),
            Op::Box { x, y, w, h, c } => bm.frame_rect(*x, *y, *w, *h, *c),
            Op::Line { x0, y0, x1, y1, c } => bm.line(*x0, *y0, *x1, *y1, *c),
            Op::Fill { x, y, c } => bm.fill(*x, *y, *c),
            Op::FlipH => bm.flip_h(),
            Op::FlipV => bm.flip_v(),
            Op::Shift { dx, dy } => bm.shift(*dx, *dy),
            Op::Move { x, y, w, h, dx, dy } => bm.move_region(*x, *y, *w, *h, *dx, *dy),
            Op::Swap { from, to, region } => match region {
                Some((x, y, w, h)) => bm.swap_in(*from, *to, *x, *y, *w, *h),
                None => bm.swap(*from, *to),
            },
            Op::Outline { c } => bm.outline(*c),
            Op::Selout { c, pairs } => bm.selout(*c, pairs),
            Op::Rim { c, dx, dy, pairs } => bm.rim(*c, *dx, *dy, pairs),
            Op::Model(m) => {
                let ramps = m
                    .prims
                    .iter()
                    .map(|p| {
                        if p.ramp == crate::model::OCCLUDER {
                            return Ok(Vec::new());
                        }
                        self.ramp(&p.ramp).map_err(|e| Error::at(p.line, e.msg))
                    })
                    .collect::<Result<Vec<_>>>()?;
                let decal_maps = m
                    .decals
                    .iter()
                    .map(|d| self.get(&d.part).map_err(|e| Error::at(d.line, e.msg)))
                    .collect::<Result<Vec<_>>>()?;
                crate::model::render_with_decals(bm, &self.doc.palette, m, &ramps, &decal_maps);
            }
            Op::Vector(vb) => crate::vector::render(bm, &self.doc.palette, vb),
            Op::Image(im) => {
                crate::deform::render_image(bm, &self.doc.palette, self.doc.base_dir.as_deref(), im)?;
            }
            Op::Deform(df) => crate::deform::render_deform(bm, &self.doc.palette, df),
            Op::Mirror => bm.mirror(),
            Op::Ellipse { x, y, w, h, c } => bm.ellipse(*x, *y, *w, *h, *c),
            Op::Poly { c, points } => bm.poly(points, *c),
            Op::Stamp { name, x, y } => {
                let src = self.get(name)?;
                if src.has_rgba() || bm.has_rgba() {
                    bm.stamp_rgba(&src, *x, *y, &self.doc.palette);
                } else {
                    bm.stamp(&src, *x, *y, &self.soft);
                }
            }
            Op::StampRot {
                name,
                x,
                y,
                deg,
                pivot,
            } => {
                let src = self.get(name)?;
                let pivot = match pivot {
                    Some((px, py)) => (*px as f32 + 0.5, *py as f32 + 0.5),
                    None => (src.width() as f32 / 2.0, src.height() as f32 / 2.0),
                };
                if *deg == 0 {
                    // 돌리지 않으면 피벗이 제자리 — 8배 확대·표본을 건너뛴다 (결과는 같다)
                    bm.stamp(&src, *x, *y, &self.soft);
                } else {
                    bm.stamp_rotated(&src, *x, *y, *deg as f32, pivot, &self.soft);
                }
            }
            Op::Shade {
                ramp,
                steps,
                region,
            } => bm.shade(&self.ramp(ramp)?, *steps, *region),
            Op::Mask { keys, ops } => {
                let before = bm.clone();
                let mut work = bm.clone();
                for at in ops {
                    self.apply(&mut work, &at.op)
                        .map_err(|e| Error::at(at.line, e.msg))?;
                }
                bm.keep_where(&before, &work, keys);
            }
            Op::Pattern { name, x, y } => {
                let src = self.get(name)?;
                bm.tile(&src, *x, *y, &self.soft);
            }
            Op::Aa { c, pairs } => bm.aa(*c, pairs),
            Op::Dither { a, b, region } => bm.dither(*a, *b, *region),
            Op::Speckle {
                a,
                b,
                percent,
                seed,
            } => bm.speckle(*a, *b, *percent, *seed),
            Op::Light {
                ramp,
                radius,
                dark,
                light,
            } => bm.light(&self.ramp(ramp)?, *radius, *dark, *light),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse;

    fn doc(body: &str) -> Document {
        parse(&format!(
            "canvas 1\ncell 3 2\npalette\n  A #ff0000\n  B #0000ff\nend\n{body}"
        ))
        .unwrap()
    }

    #[test]
    fn derived_frames_follow_their_base() {
        let d = doc("
frame a
  grid
    AB.
    ...
  end
end
frame b = a
  flip_h
  swap A B
end
");
        let mut r = Resolver::new(&d);
        assert_eq!(r.get("b").unwrap().rows(), [".BB", "..."]);
        assert_eq!(r.get("a").unwrap().rows(), ["AB.", "..."], "바탕은 그대로");
    }

    #[test]
    fn stamps_compose_parts() {
        let d = doc("
part dot 1 1
  px 0 0 B
end
frame a
  stamp dot 1 1
  stamp dot 2 1
end
");
        assert_eq!(Resolver::new(&d).get("a").unwrap().rows(), ["...", ".BB"]);
    }

    #[test]
    fn mask_limits_ops_to_the_original_colours() {
        let d = doc("
part dots 2 1
  px 0 0 B
end
frame a
  grid
    AA.
    AB.
  end
  mask A
    pattern dots
  end
end
");
        // A 였던 자리만 무늬가 깔린다 — B·투명은 그대로.
        assert_eq!(Resolver::new(&d).get("a").unwrap().rows(), ["BA.", "BB."]);
    }

    #[test]
    fn cycles_are_reported_with_their_path() {
        let d = doc("
frame a = b
end
frame b = a
end
");
        let e = Resolver::new(&d).get("a").unwrap_err().to_string();
        assert!(e.contains("a → b → a"), "{e}");

        let d = doc("
frame a
  stamp a 0 0
end
");
        let e = Resolver::new(&d).get("a").unwrap_err().to_string();
        assert!(e.contains("순환"), "{e}");
    }
}
