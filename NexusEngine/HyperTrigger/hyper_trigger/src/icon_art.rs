//! 앱 아이콘 (임시) — 어두운 둥근 네모에 주황 조준선. 진짜 그림이 생기면 [`rgba`] 만 바꾸면 된다.
//!
//! 창 아이콘(`main.rs`)과 실행 파일 아이콘(`build.rs` 가 이 파일을 `#[path]` 로 같이 쓴다)이 모두 여기서 나온다.

/// `size`×`size` 아이콘의 RGBA (8bit, sRGB, 좌상단부터 행 우선).
#[must_use]
pub fn rgba(size: u32) -> Vec<u8> {
    const SUB: u32 = 4; // 가장자리를 부드럽게 — 픽셀마다 4×4 표본
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let mut sum = [0u32; 4];
            for s in 0..SUB * SUB {
                let at = |p: u32, k: u32| {
                    (p as f32 + (k as f32 + 0.5) / SUB as f32) / size as f32 * 2.0 - 1.0
                };
                if let Some(c) = sample(at(x, s % SUB), at(y, s / SUB)) {
                    for (total, v) in sum.iter_mut().zip(c) {
                        *total += u32::from(v);
                    }
                    sum[3] += 1;
                }
            }
            let n = sum[3].max(1);
            out.extend(sum[..3].iter().map(|v| (v / n) as u8));
            out.push((sum[3] * 255 / (SUB * SUB)) as u8);
        }
    }
    out
}

/// `[-1, 1]` 좌표의 색 — 둥근 네모 밖이면 `None`.
fn sample(x: f32, y: f32) -> Option<[u8; 3]> {
    const CORNER: f32 = 0.42;
    let (ax, ay) = (x.abs(), y.abs());
    let edge = (ax - (1.0 - CORNER))
        .max(0.0)
        .hypot((ay - (1.0 - CORNER)).max(0.0));
    if edge > CORNER {
        return None;
    }
    let r = x.hypot(y);
    let ring = (0.44..0.60).contains(&r);
    let tick = ax.min(ay) < 0.08 && (0.32..0.80).contains(&ax.max(ay));
    Some(if ring || tick || r < 0.12 {
        [0xff, 0x7a, 0x2e]
    } else {
        [0x1d, 0x20, 0x33]
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_icon_is_a_crosshair_on_a_rounded_square() {
        let n = 64usize;
        let px = super::rgba(n as u32);
        assert_eq!(px.len(), n * n * 4);
        assert_eq!(px[3], 0, "모서리 밖은 투명");
        let mid = (n / 2 * n + n / 2) * 4;
        assert_eq!(&px[mid..mid + 4], &[0xff, 0x7a, 0x2e, 255]);
    }
}
