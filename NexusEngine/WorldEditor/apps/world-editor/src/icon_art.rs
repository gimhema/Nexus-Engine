//! 앱 아이콘 (임시) — 엔진 내장 마커 그림(`assets/sprites/markers.png`)의 정면 캐릭터를 둥근 네모 위에 올린다.
//!
//! 진짜 아이콘 그림이 생기면 이 파일의 [`rgba`] 만 그 그림을 읽게 바꾸면 된다 — 창 아이콘(`main.rs`·`nexus-game`)과
//! exe 파일 아이콘(`build.rs` 가 이 파일을 `#[path]` 로 같이 쓴다)이 모두 여기서 나온다.
//! Rust·cargo 는 기본 아이콘을 주지 않는다 — 지정하지 않으면 OS 의 빈 실행 파일 그림이 뜬다.
//!
//! `png` 크레이트와 표준 라이브러리만 쓴다 (빌드 스크립트에서도 돌아야 한다).

/// 어느 실행 파일의 아이콘인가 — 바탕색으로 구분한다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconKind {
    /// 에디터 — 남색 바탕.
    Editor,
    /// 게임 — 초록 바탕.
    Game,
}

const MARKERS: &[u8] = include_bytes!("../../../assets/sprites/markers.png");
/// 마커 시트 칸 (32×48) 과 정면(남쪽) 대기 첫 칸 — 행 = 방향(동·북·서·남), 열 = 프레임.
const CELL: (u32, u32) = (32, 48);
const FRONT: (u32, u32) = (0, 3);

/// `size`×`size` 아이콘의 RGBA (8bit, sRGB, 좌상단부터 행 우선).
///
/// # Panics
/// 내장 마커 그림이 PNG 로 읽히지 않으면 — 저장소에 들어 있는 파일이라 일어나지 않는다.
#[must_use]
pub fn rgba(kind: IconKind, size: u32) -> Vec<u8> {
    let (w, h, src) = decode(MARKERS);
    let (back, edge, tint): ([u8; 3], [u8; 3], [u8; 3]) = match kind {
        IconKind::Editor => ([0x2a, 0x3a, 0x6e], [0x8a, 0xa8, 0xe8], [0xff, 0xd8, 0x7a]),
        IconKind::Game => ([0x2c, 0x5e, 0x36], [0x96, 0xd8, 0x86], [0xf4, 0xf0, 0xe0]),
    };
    let n = size.max(1) as usize;
    let mut out = vec![0u8; n * n * 4];
    let r = n as f32 * 0.2; // 모서리 반지름
    let border = (n as f32 / 32.0).max(1.0);
    // 캐릭터 — 아이콘 높이의 80% 로, 가운데에
    let scale = n as f32 * 0.8 / CELL.1 as f32;
    let (cw, ch) = (CELL.0 as f32 * scale, CELL.1 as f32 * scale);
    let (ox, oy) = ((n as f32 - cw) * 0.5, (n as f32 - ch) * 0.5);
    for y in 0..n {
        for x in 0..n {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            // 둥근 네모: 모서리 원 밖이면 투명
            let dx = (r - fx).max(fx - (n as f32 - r)).max(0.0);
            let dy = (r - fy).max(fy - (n as f32 - r)).max(0.0);
            let d = (dx * dx + dy * dy).sqrt();
            if d > r {
                continue;
            }
            let near_edge = fx < border
                || fy < border
                || fx > n as f32 - border
                || fy > n as f32 - border
                || d > r - border;
            let mut px = if near_edge { edge } else { back };
            // 캐릭터 (가장 가까운 칸 — 도트가 뭉개지지 않게)
            let (sx, sy) = ((fx - ox) / scale, (fy - oy) / scale);
            if sx >= 0.0 && sy >= 0.0 && (sx as u32) < CELL.0 && (sy as u32) < CELL.1 {
                let gx = FRONT.0 * CELL.0 + sx as u32;
                let gy = FRONT.1 * CELL.1 + sy as u32;
                if gx < w && gy < h {
                    let i = ((gy * w + gx) * 4) as usize;
                    if src[i + 3] >= 128 {
                        for c in 0..3 {
                            px[c] = (u32::from(src[i + c]) * u32::from(tint[c]) / 255) as u8;
                        }
                    }
                }
            }
            let o = (y * n + x) * 4;
            out[o..o + 3].copy_from_slice(&px);
            out[o + 3] = 255;
        }
    }
    out
}

/// Windows `.ico` — PNG 를 담은 항목 여럿(16·32·48·256). Vista 부터 PNG 항목을 읽는다.
#[must_use]
pub fn ico(kind: IconKind) -> Vec<u8> {
    let sizes = [16u32, 32, 48, 256];
    let pngs: Vec<Vec<u8>> = sizes.iter().map(|&s| encode(s, &rgba(kind, s))).collect();
    let mut out = Vec::new();
    out.extend_from_slice(&[0, 0, 1, 0]); // 예약 · 종류 1 = 아이콘
    out.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (s, png) in sizes.iter().zip(&pngs) {
        let b = if *s >= 256 { 0 } else { *s as u8 }; // 0 = 256
        out.extend_from_slice(&[b, b, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes()); // 색 평면
        out.extend_from_slice(&32u16.to_le_bytes()); // 비트 수
        out.extend_from_slice(&(png.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += png.len() as u32;
    }
    for png in pngs {
        out.extend_from_slice(&png);
    }
    out
}

/// RGBA → PNG 바이트.
///
/// # Panics
/// PNG 인코더가 메모리 버퍼에 쓰지 못하면 — 일어나지 않는다.
#[must_use]
pub fn encode(size: u32, rgba: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut bytes, size, size);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().expect("PNG 머리");
        w.write_image_data(rgba).expect("PNG 그림");
    }
    bytes
}

/// 내장 PNG → (너비, 높이, RGBA 8bit).
fn decode(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().expect("내장 마커 PNG");
    let mut buf = vec![0; reader.output_buffer_size().expect("크기")];
    let info = reader.next_frame(&mut buf).expect("내장 마커 PNG 칸");
    let src = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => src.to_vec(),
        png::ColorType::Rgb => src
            .chunks_exact(3)
            .flat_map(|p| [p[0], p[1], p[2], 0xFF])
            .collect(),
        png::ColorType::GrayscaleAlpha => src
            .chunks_exact(2)
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        _ => src.iter().flat_map(|&g| [g, g, g, 0xFF]).collect(),
    };
    (info.width, info.height, rgba)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_has_a_transparent_corner_a_coloured_body_and_a_valid_ico() {
        let n = 64;
        let px = rgba(IconKind::Editor, n);
        assert_eq!(px.len(), (n * n * 4) as usize);
        assert_eq!(px[3], 0, "둥근 모서리 밖은 투명");
        let mid = ((n / 2 * n + n / 2) * 4) as usize;
        assert_eq!(px[mid + 3], 255, "가운데는 불투명");
        assert_ne!(rgba(IconKind::Game, n), px, "게임과 에디터는 다른 그림");
        let ico = ico(IconKind::Game);
        assert_eq!(&ico[..4], &[0, 0, 1, 0]);
        assert_eq!(u16::from_le_bytes([ico[4], ico[5]]), 4, "크기 넷");
    }
}
