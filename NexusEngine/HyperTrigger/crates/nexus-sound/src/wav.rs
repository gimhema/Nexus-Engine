//! `.wav` 읽기·쓰기 (PCM 16·24·32비트, 32비트 실수).

use crate::synth::Clip;

/// 16비트 `.wav` 바이트.
#[must_use]
pub fn encode(clip: &Clip) -> Vec<u8> {
    let channels = clip.channels.len().max(1) as u16;
    let frames = clip.frames();
    let data = frames as u32 * u32::from(channels) * 2;
    let mut out = Vec::with_capacity(44 + data as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&clip.rate.to_le_bytes());
    out.extend_from_slice(&(clip.rate * u32::from(channels) * 2).to_le_bytes());
    out.extend_from_slice(&(channels * 2).to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for n in 0..frames {
        for ch in &clip.channels {
            let v = (ch[n].clamp(-1.0, 1.0) * 32767.0).round() as i16;
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
    out
}

/// `.wav` 를 읽는다.
///
/// # Errors
/// `.wav` 가 아니거나 다루지 않는 형식이면.
pub fn decode(bytes: &[u8]) -> Result<Clip, String> {
    let bad = || String::from("wav 파일이 아니거나 깨졌습니다");
    if bytes.get(..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WAVE") {
        return Err(bad());
    }
    let u16_at = |at: usize| -> Option<u16> {
        Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
    };
    let u32_at = |at: usize| -> Option<u32> {
        Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
    };
    let mut at = 12;
    let mut format = None;
    while let (Some(id), Some(len)) = (bytes.get(at..at + 4), u32_at(at + 4)) {
        let body = at + 8;
        if id == b"fmt " {
            let mut tag = u16_at(body).ok_or_else(bad)?;
            // 확장 형식은 실제 형식이 뒤에 있다
            if tag == 0xFFFE {
                tag = u16_at(body + 24).ok_or_else(bad)?;
            }
            format = Some((
                tag,
                usize::from(u16_at(body + 2).ok_or_else(bad)?),
                u32_at(body + 4).ok_or_else(bad)?,
                u16_at(body + 14).ok_or_else(bad)?,
            ));
        } else if id == b"data" {
            let (tag, channels, rate, bits) = format.ok_or_else(bad)?;
            if channels == 0 || rate == 0 {
                return Err(bad());
            }
            let end = body.saturating_add(len as usize).min(bytes.len());
            let data = &bytes[body..end];
            let samples: Vec<f32> = match (tag, bits) {
                (1, 16) => data
                    .chunks_exact(2)
                    .map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0)
                    .collect(),
                (1, 24) => data
                    .chunks_exact(3)
                    .map(|b| i32::from_le_bytes([0, b[0], b[1], b[2]]) as f32 / 2_147_483_648.0)
                    .collect(),
                (1, 32) => data
                    .chunks_exact(4)
                    .map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32 / 2_147_483_648.0)
                    .collect(),
                (3, 32) => data
                    .chunks_exact(4)
                    .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                    .map(|v| if v.is_finite() { v } else { 0.0 })
                    .collect(),
                _ => {
                    return Err(format!(
                        "다루지 않는 wav 형식입니다 (종류 {tag}, {bits}비트) — PCM 16·24·32비트나 32비트 실수로 저장해 주세요"
                    ));
                }
            };
            let frames = samples.len() / channels;
            return Ok(Clip {
                rate,
                channels: (0..channels)
                    .map(|c| (0..frames).map(|n| samples[n * channels + c]).collect())
                    .collect(),
            });
        }
        // 덩어리는 짝수 자리에 맞춘다
        at = body
            .saturating_add(len as usize)
            .saturating_add(len as usize & 1);
    }
    Err(bad())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clip_survives_the_file() {
        let clip = Clip {
            rate: 44_100,
            channels: vec![vec![0.0, 0.5, -1.0], vec![0.25, -0.25, 1.0]],
        };
        let back = decode(&encode(&clip)).unwrap();
        for (a, b) in clip.channels.iter().zip(&back.channels) {
            for (x, y) in a.iter().zip(b) {
                assert!((x - y).abs() < 1e-3);
            }
        }
        assert!(decode(b"RIFF").is_err());
        assert!(decode(&encode(&clip)[..30]).is_err());
    }
}
