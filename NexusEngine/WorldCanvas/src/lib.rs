//! WorldCanvas — WorldEditor 용 픽셀 스프라이트 저작 도구.
//!
//! 원본은 텍스트(`.canvas`)다. 한 글자가 한 픽셀이고, 프레임은 다른 프레임에 연산을 쌓아
//! 파생시킬 수 있다. 원본에서 시트 PNG 와 WorldEditor 시트 정의(`.sheet.ron`)를 만든다.
//! 월드도 그린다 — 타일 그림과 맵 조각(한 글자가 한 칸)에서 타일셋 PNG 와 `.map.ron` ([`world`]).
//!
//! 흐름: [`parse`](parse::parse) → [`Resolver`](resolve::Resolver) → [`export`] / [`preview`].

#![forbid(unsafe_code)]

pub mod analyze;
pub mod bitmap;
pub mod color;
pub mod deform;
pub mod doc;
pub mod error;
pub mod eye;
pub mod export;
pub mod import;
pub mod lint;
pub mod mesh3d;
pub mod model;
pub mod mouth;
pub mod parse;
pub mod preview;
pub mod profile;
pub mod resolve;
pub mod vector;
pub mod verify;
pub mod world;
