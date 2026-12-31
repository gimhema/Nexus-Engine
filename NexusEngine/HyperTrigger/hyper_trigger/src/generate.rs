//! 프롬프트 → 게임 명세 — Claude API 로.
//!
//! Claude 에게 **지금 명세(JSON) + 요청**을 주고, [`GenReply`] 형식(구조화 출력)으로 **새 명세 전체**를 받는다.
//! 엔진은 받은 명세를 다듬어([`GameSpec::sanitize`]) 그대로 세운다. 코드를 만들게 하지 않는다 —
//! 다시 빌드하지 않아도 되고, 결과가 늘 엔진이 아는 범위 안에 있다.
//!
//! | | |
//! |---|---|
//! | 모델 | `claude-opus-5-5`, 적응형 사고, effort `medium` (응답 시간과 품질의 균형 — 대화형 도구라서) |
//! | 거절 | 서버 쪽 대체 모델(`fallbacks: default`) — 거절되면 서버가 다른 모델로 다시 답한다 |
//! | 스트리밍 | 명세가 길 수 있어(블록 수천 개) 스트림으로 받고 끝난 메시지만 쓴다 |
//! | 스레드 | 창이 멈추지 않게 요청마다 스레드 하나 + 그 안의 tokio 런타임. 결과는 채널로 [`Generator::poll`] |
//! | 인증 | `Client::from_env()` — `ant auth login` 의 로그인, 또는 `ANTHROPIC_API_KEY` |
//!
//! 요청 본문을 만드는 일([`request_text`])과 답을 읽는 일([`read_reply`])은 네트워크 없이 시험한다.

use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use anthropic::Client;
use anthropic::types::beta::messages::{
    BetaEffortLevel, BetaFallbacksParam, BetaJsonOutputFormat, BetaMessage, BetaMessageParam,
    BetaOutputConfig, BetaStopReason, BetaThinkingConfigAdaptive, MessageCreateParams,
};
use schemars::JsonSchema;
use serde::Deserialize;

use crate::spec::GameSpec;

/// 쓰는 모델.
pub const MODEL: &str = "claude-opus-5-5";
/// 답 길이 상한 — 큰 레벨(블록 수천 개)도 들어가게. 스트리밍이라 시간 초과 걱정은 없다.
const MAX_TOKENS: i64 = 64_000;
/// 이전 요청을 몇 개까지 같이 보내나 (맥락용).
const HISTORY_LIMIT: usize = 6;

/// 시스템 프롬프트 — 엔진이 할 수 있는 것과 좌표 규약.
const SYSTEM: &str = "\
당신은 HyperTrigger 엔진의 게임 디자이너입니다. 사용자의 요청을 읽고 1인칭 슈팅(FPS) 게임 하나를 \
엔진의 게임 명세 JSON 으로 만듭니다. 엔진은 이 명세를 그대로 조립해 바로 플레이하게 합니다.

엔진이 할 수 있는 것 (이것뿐입니다):
- 지형: 축 정렬 상자(blocks)만. 바닥·벽·기둥·계단·다리·건물·엄폐물을 모두 상자로 쌓습니다. 회전·경사는 없습니다.
  계단은 높이 0.4m 이하 단을 이어 붙이면 걸어서 오릅니다. 그보다 높은 단은 점프(jump_speed)로 오릅니다.
- 플레이어: 걷기·점프·사격. 무기는 숫자키 1~9 로 바꿉니다.
- 속성(element): 속성 탄으로 피해를 주면 상태가 쌓여 걸립니다 — Fire 화상, Cold 느려짐, Shock 실드에 강함, Virus 적의 공격 약화. Physical 은 상태가 없습니다.
  걸린 적을 짝 속성으로 맞히면 반응합니다: Fire+Physical 폭발, Shock+Virus 전자전(기절), Shock+Fire 방사능. 무기를 여럿 줄 때는 짝이 되는 속성을 섞으세요.
  머리를 맞히면 1.5배입니다. 적의 shield 는 체력보다 먼저 깎이는 실드 — 강한 적에게만 조금 주세요.
- 탄(무기와 적의 shot): speed 0 이면 즉발(히트스캔 — 권총·소총·산탄총·저격). speed 를 주면 눈에 보이게 날아가는 투사체입니다 —
  로켓(speed 30, blast_radius 4), 유탄(speed 20, gravity 1, bounces 2, blast_radius 4.5), 플라즈마(speed 40, 폭발 없음).
  폭발은 거리에 따라 줄고 벽 뒤는 막아 주며, 자기 폭발에는 조금 다치고 밀려납니다(로켓 점프).
  적의 즉발 탄은 명중률로만 정해져 피할 수 없고, 투사체(speed 12~18)는 옆으로 움직여 피할 수 있습니다 — 엘리트·보스·포탑에 어울립니다.
- 이동 능력(player.moves): 달리기(Shift), 회피(Ctrl — 짧게 미끄러지며 그동안 적 탄을 피함), 공중 점프(air_jumps — 1 이면 더블 점프),
  호버(hover_seconds — 공중에서 Space 를 누르고 있으면 떠 있음), 그래플(grapple_range — E 로 조준한 상자에 갈고리를 걸고 끌려감),
  난간 오르기(mantle_height — 공중에서 벽 윗면을 잡고 올라섬, 낮은 턱은 뛰어넘음), 벽 오르기(climb_height — 벽을 보고 앞 + Space 유지),
  벽 달리기(wall_run_seconds — 달리며 뛰어 옆 벽에 붙음). 벽에 붙은 채 Space 를 새로 누르면 벽을 차고 뜁니다.
  앉기(C)는 늘 있어 1.2m 엄폐물에 숨고 1.2m 틈을 지납니다. 슬라이딩(slide_distance — 달리다 C)은 낮은 틈을 빠르게 지납니다.
  난간 오르기가 있으면 떨어지다 난간에 매달려 옆으로 가거나 쏠 수 있습니다.
  레벨을 능력에 맞게 짜십시오 — 그래플이 있으면 높은 곳·건너편 발판을, 호버·더블 점프가 있으면 넓은 틈을,
  벽 타기가 있으면 점프로는 닿지 않는 3~5m 벽 위의 지름길이나 틈 옆에 길게(8m 이상) 이어진 벽을 둡니다. 없는 능력은 0.
  점프 0.9m + 벽 오르기 + 난간 오르기를 더한 높이보다 낮은 바깥벽은 넘어갈 수 있으니, 가두려면 그보다 높게 쌓으십시오.
- 적: 플레이어를 보면(시선이 상자에 막히지 않으면) 다가와 사거리 안에서 쏩니다. speed 0 이면 포탑.
- 목표: KillAll(모두 처치) / Reach(지점 도달) / Survive(시간 버티기).
- 조명: 해(environment.sun — 높이·방향·색·세기, 실내·밤은 세기 0), 하늘 주변광(environment.ambient), 점광원(lights),
  거리 안개(environment.fog — 끝 거리 0 이면 없음, 보통 하늘 색). 상자 지형은 그림자와 구석 어둠이 자동으로 생기고
  빛은 벽을 뚫지 않습니다. 광원은 지형에 미리 구워지므로 많이 둬도(최대 256) 느려지지 않습니다 —
  밤·실내·지하는 ambient 를 낮추고 횃불·등·창문 빛 같은 광원을 넉넉히 두어 분위기를 만드십시오.
  노을은 해를 낮게(10~20도) 주황색으로, 안개 낀 날은 fog 를 가깝게 둡니다.
- 모델: 적은 봇 모델로 그립니다 — bot_training(연습용·약한 적), bot_trooper(기본 병사), bot_heavy(중장갑·엘리트, 체력을 높게),
  bot_assassin(근접 — attack_range 2.4, speed 6 이상), bot_shield(guard 0.85 — 옆·뒤로 돌아가야 뚫린다), bot_sniper(attack_range 60 이상, 느린 연사, shot.speed 75),
  beast_gnawer(무리로 달려드는 작은 짐승 — height 1.0, attack_range 1.9, speed 6 이상, organic true), beast_brute(큰 짐승 — height 2.4, attack_range 3, organic true),
  bot_boss_spider·bot_boss_titan(보스 — 체력 800 이상, 폭발하는 투사체, 한 판에 하나, 넓은 공간에). 섞어 쓰면 싸움이 다채로워집니다.
 
  무기마다 1인칭 모델을 고릅니다 — weapon_pistol·weapon_smg·weapon_assault_rifle·weapon_shotgun·weapon_sniper_rifle·
  weapon_grenade_launcher·weapon_rocket_launcher·weapon_plasma_rifle (성능에 맞게).
  재장전 방식(reload_style)은 모델에 맞춥니다 — 권총 Pistol, 기관단총·소총·로켓·플라즈마 Mag, 산탄총·유탄 발사기 Pump, 저격 Bolt.
  투사체는 탄 모델(shot.model)도 고릅니다 — projectile_grenade·projectile_rocket·projectile_plasma. 즉발은 빈 문자열.
- 표면 텍스처(blocks[].texture): 요청에 적힌 이름 중에서 재질에 맞게 고릅니다. 무늬만 입히고 색은 color 가 정하므로
  color 는 재질의 색으로 둡니다(벽돌은 붉은 갈색, 나무는 황토색, 풀밭은 초록). 이 프로젝트의 그림은 제 색이 있으니 color 를 [1,1,1] 로.
  넓은 바닥·벽·상자에는 되도록 입히고, 얇은 띠·장식·네온처럼 단색이 나은 것은 빈 문자열로 둡니다.
- 소품(props): 요청 맨 앞에 적힌 소품 모델로 장식·엄폐물을 놓습니다(화로·상자·기둥·나무·바위 등). solid 면 막히고 총알도 막습니다.
  키(height)는 실제 크기로 — 통 1m, 기둥 3~4m, 나무 5~8m. 목록에 없는 이름은 쓰지 마십시오.
- 화풍(environment.style): 기본은 Comic — 굵은 잉크 외곽선, 끊긴 명암 단계(bands), 그늘의 빗금(hatching),
  푸르거나 보랏빛 그늘색(shade_tint), 살짝 높인 채도. 사용자가 사실적·부드러운 그림을 원할 때만 Clean 으로.
  코믹은 색이 선명할수록 살아납니다 — 블록·적 색을 탁하게 섞지 말고 또렷한 색 몇 가지로 나누십시오.

좌표 규약: 단위는 미터, Z 가 위(Z-up). 기본 바닥 윗면은 z = 0. 사람 키 1.8m, 문 폭 1.2m 이상, 복도 폭 2m 이상.
위치(spawn, enemy pos)는 발 밑 점이므로 상자 윗면 위에 둡니다(상자 안에 묻히지 않게). 플레이어가 서 있을 바닥을 반드시 깝니다.
레벨이 막혀서 목표를 이룰 수 없게 만들지 마십시오. 첫 적은 시작 지점에서 바로 쏘지 못하게 15m 이상 떨어뜨리거나 엄폐물 뒤에 둡니다.
색은 sRGB 0..1. 제목·설명·이름·목표 문장은 사용자의 언어로 씁니다.

현재 명세가 주어지면 요청대로 **고친 명세 전체**를 돌려줍니다. 요청과 관계없는 부분은 그대로 둡니다.
summary 에는 무엇을 만들었거나 바꿨는지 한두 문장으로 씁니다.";

/// Claude 가 돌려주는 답.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct GenReply {
    /// 무엇을 만들었거나 바꿨는지 한두 문장 (사용자의 언어로).
    pub summary: String,
    /// 새 게임 명세 전체.
    pub game: GameSpec,
}

/// 끝난 요청 하나.
#[derive(Debug)]
pub enum GenEvent {
    Done {
        spec: Box<GameSpec>,
        summary: String,
        /// 엔진이 다듬은 것 (개수 상한 등).
        notes: Vec<String>,
        elapsed: Duration,
    },
    Failed(String),
}

/// 진행 중인 요청 — 하나씩만.
#[derive(Debug, Default)]
pub struct Generator {
    pending: Option<(Receiver<GenEvent>, Instant)>,
}

impl Generator {
    /// 요청 중인가 — 그렇다면 언제부터.
    #[must_use]
    pub fn busy_since(&self) -> Option<Instant> {
        self.pending.as_ref().map(|(_, at)| *at)
    }

    /// 요청을 보낸다. 이미 하나가 돌고 있으면 아무것도 하지 않고 `false`.
    ///
    /// `history` 는 이전 요청과 그 요약(오래된 것부터). `fresh` 면 지금 명세를 보내지 않고 새로 만든다.
    pub fn start(
        &mut self,
        current: &GameSpec,
        history: &[(String, String)],
        prompt: &str,
        fresh: bool,
        textures: &[String],
    ) -> bool {
        if self.pending.is_some() {
            return false;
        }
        let props = crate::models::prop_catalog();
        let text = request_text(current, history, prompt, fresh, &props, textures);
        let (tx, rx) = channel();
        let started = Instant::now();
        let spawned = std::thread::Builder::new()
            .name(String::from("hyper-gen"))
            .spawn(move || {
                let event = match run_blocking(text) {
                    Ok(message) => match read_reply(&message) {
                        Ok((spec, summary, notes)) => GenEvent::Done {
                            spec: Box::new(spec),
                            summary,
                            notes,
                            elapsed: started.elapsed(),
                        },
                        Err(e) => GenEvent::Failed(e),
                    },
                    Err(e) => GenEvent::Failed(e),
                };
                // 창이 먼저 닫혔으면 받을 쪽이 없다 — 버린다.
                let _ = tx.send(event);
            });
        if let Err(e) = spawned {
            let (tx, rx) = channel();
            let _ = tx.send(GenEvent::Failed(format!("요청 스레드를 만들지 못함 — {e}")));
            self.pending = Some((rx, started));
            return true;
        }
        self.pending = Some((rx, started));
        true
    }

    /// 끝났으면 결과를 꺼낸다.
    pub fn poll(&mut self) -> Option<GenEvent> {
        let (rx, _) = self.pending.as_ref()?;
        match rx.try_recv() {
            Ok(event) => {
                self.pending = None;
                Some(event)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.pending = None;
                Some(GenEvent::Failed(String::from("요청 스레드가 답 없이 끝남")))
            }
        }
    }
}

/// 사용자 메시지 본문.
#[must_use]
pub fn request_text(
    current: &GameSpec,
    history: &[(String, String)],
    prompt: &str,
    fresh: bool,
    props: &[String],
    textures: &[String],
) -> String {
    let mut text = String::new();
    if !props.is_empty() {
        text.push_str("쓸 수 있는 소품 모델(props[].model): ");
        text.push_str(&props.join(", "));
        text.push_str("\n\n");
    }
    let builtin = crate::surface::BUILTIN.map(|(name, _, what)| format!("{name}({what})"));
    text.push_str("쓸 수 있는 표면 텍스처(blocks[].texture): ");
    text.push_str(&builtin.join(", "));
    if !textures.is_empty() {
        text.push_str(" / 이 프로젝트의 그림: ");
        text.push_str(&textures.join(", "));
    }
    text.push_str("\n\n");
    let skip = history.len().saturating_sub(HISTORY_LIMIT);
    if history.len() > skip {
        text.push_str("지금까지의 요청과 결과 (오래된 것부터):\n");
        for (asked, summary) in &history[skip..] {
            text.push_str(&format!("- 요청: {asked}\n  결과: {summary}\n"));
        }
        text.push('\n');
    }
    if fresh {
        text.push_str("지금 게임은 버리고 처음부터 새로 만듭니다.\n\n");
    } else {
        text.push_str("현재 게임 명세(JSON):\n");
        text.push_str(&current.to_json());
        text.push('\n');
    }
    text.push_str("요청: ");
    text.push_str(prompt.trim());
    text
}

/// 받은 메시지에서 명세를 꺼낸다 — 거절·잘림·형식 오류는 사람이 읽을 문장으로.
pub fn read_reply(message: &BetaMessage) -> Result<(GameSpec, String, Vec<String>), String> {
    match &message.stop_reason {
        Some(BetaStopReason::Refusal) => {
            return Err(String::from(
                "Claude 가 이 요청을 거절했습니다 — 요청을 바꿔 다시 시도하세요",
            ));
        }
        Some(BetaStopReason::MaxTokens) => {
            return Err(String::from(
                "답이 너무 길어 잘렸습니다 — 더 작은 레벨을 요청하세요",
            ));
        }
        _ => {}
    }
    let reply: GenReply = message
        .parse_output()
        .map_err(|e| format!("답을 게임 명세로 읽지 못함 — {e}"))?;
    let mut spec = reply.game;
    let notes = spec.sanitize();
    Ok((spec, reply.summary, notes))
}

fn run_blocking(text: String) -> Result<BetaMessage, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("런타임을 만들지 못함 — {e}"))?;
    runtime.block_on(request(text))
}

async fn request(text: String) -> Result<BetaMessage, String> {
    let client = Client::from_env().map_err(|e| {
        format!(
            "Claude 에 연결할 인증 정보가 없습니다 — 터미널에서 `ant auth login` 으로 로그인하거나 \
             ANTHROPIC_API_KEY 를 설정한 뒤 다시 실행하세요 ({e})"
        )
    })?;
    let params = MessageCreateParams::new(MODEL, [BetaMessageParam::user(text)], MAX_TOKENS)
        .system(SYSTEM)
        .thinking(BetaThinkingConfigAdaptive::new())
        .output_config(
            BetaOutputConfig::new()
                .format(BetaJsonOutputFormat::for_type::<GenReply>())
                .effort(BetaEffortLevel::Medium),
        )
        .add_beta("server-side-fallback-2026-07-01")
        .fallbacks(BetaFallbacksParam::Default);
    let stream = client
        .beta()
        .messages()
        .create_stream(params)
        .accumulate()
        .await
        .map_err(|e| format!("Claude 요청 실패 — {e}"))?;
    stream
        .final_message()
        .await
        .map_err(|e| format!("Claude 응답 실패 — {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_carries_the_current_game_and_recent_history() {
        let spec = GameSpec::starter();
        let history: Vec<(String, String)> = (0..10)
            .map(|i| (format!("요청{i}"), format!("결과{i}")))
            .collect();
        let text = request_text(&spec, &history, "  적을 두 배로  ", false, &[], &[]);
        assert!(text.contains("\"title\": \"연습장\""));
        assert!(text.ends_with("요청: 적을 두 배로"));
        assert!(!text.contains("요청3"), "오래된 것은 뺀다");
        assert!(text.contains("요청4") && text.contains("결과9"));

        let fresh = request_text(
            &spec,
            &[],
            "사막 기지",
            true,
            &[String::from("dungeon_brazier")],
            &[String::from("poster")],
        );
        assert!(fresh.contains("brick(벽돌 벽)") && fresh.contains("이 프로젝트의 그림: poster"));
        assert!(fresh.starts_with("쓸 수 있는 소품 모델(props[].model): dungeon_brazier"));
        assert!(
            !fresh.contains("\"title\""),
            "새로 만들 때는 지금 명세를 보내지 않는다"
        );
    }

    #[test]
    fn the_output_schema_is_built_for_the_reply() {
        // 스키마가 만들어지는지 (구조화 출력에 맞게 SDK 가 고쳐 쓴다)
        let format = BetaJsonOutputFormat::for_type::<GenReply>();
        let json = serde_json::to_string(&format).unwrap();
        assert!(
            json.contains("summary") && json.contains("blocks"),
            "{json}"
        );
    }

    fn message(json: serde_json::Value) -> BetaMessage {
        serde_json::from_value(json).unwrap()
    }

    fn reply_message(text: &str, stop: &str) -> BetaMessage {
        message(serde_json::json!({
            "id": "msg_test",
            "type": "message",
            "role": "assistant",
            "model": MODEL,
            "content": [{"type": "text", "text": text}],
            "stop_reason": stop,
            "stop_sequence": null,
            "usage": {"input_tokens": 1, "output_tokens": 1}
        }))
    }

    #[test]
    fn a_reply_becomes_a_sanitized_spec() {
        let mut game = serde_json::to_value(GameSpec::starter()).unwrap();
        game["weapons"] = serde_json::json!([]);
        let text = serde_json::json!({"summary": "무기를 뺐다", "game": game}).to_string();
        let (spec, summary, notes) = read_reply(&reply_message(&text, "end_turn")).unwrap();
        assert_eq!(summary, "무기를 뺐다");
        assert!(!spec.weapons.is_empty(), "다듬기가 기본 무기를 넣는다");
        assert_eq!(notes.len(), 1);
    }

    #[test]
    fn refusals_truncation_and_garbage_are_reported() {
        let e = read_reply(&reply_message("", "refusal")).unwrap_err();
        assert!(e.contains("거절"), "{e}");
        let e = read_reply(&reply_message("{\"summary\":", "max_tokens")).unwrap_err();
        assert!(e.contains("잘렸"), "{e}");
        let e = read_reply(&reply_message("not json", "end_turn")).unwrap_err();
        assert!(e.contains("읽지 못함"), "{e}");
    }
}
