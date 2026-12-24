//! 문구 틀(`"{ammo} / {magazine}"`, `"{time_left:.0}"`, `"{.name}"`)과 보이기 조건(`"reloading"`, `"!scoped"`) 해석기.

use crate::catalog::{Row, Value, ValueSource};

/// 문구 틀에서 추출한 자리표시자 하나.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placeholder {
    /// 값 이름 (항목 필드면 앞의 `.` 을 뺀 이름).
    pub name: String,
    /// 목록·격자 줄 항목 필드인가 (`{.name}`).
    pub is_item_field: bool,
    /// 숫자 소수 자릿수 형식 (`{time_left:.0}` → `Some(0)`).
    pub precision: Option<usize>,
}

/// 문구 틀의 모든 `{...}` 자리표시자를 뽑는다.
///
/// `{{` 와 `}}` 는 리터럴 중괄호로 건너뛴다. 잘못된 형식 지정자가 있으면 `Err` 를 돌려준다.
pub fn parse_placeholders(template: &str) -> Result<Vec<Placeholder>, String> {
    let mut out = Vec::new();
    let bytes = template.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'{' {
                    i += 2;
                    continue;
                }
                let start = i + 1;
                let Some(rel_end) = template[start..].find('}') else {
                    return Err(String::from("닫히지 않은 '{' 가 있습니다"));
                };
                let inner = &template[start..start + rel_end];
                out.push(parse_spec(inner)?);
                i = start + rel_end + 1;
            }
            b'}' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'}' {
                    i += 2;
                    continue;
                }
                return Err(String::from("짝이 없는 '}' 가 있습니다"));
            }
            _ => i += 1,
        }
    }
    Ok(out)
}

fn parse_spec(inner: &str) -> Result<Placeholder, String> {
    let (raw_name, precision) = match inner.split_once(':') {
        Some((n, spec)) => {
            let p = spec
                .strip_prefix('.')
                .and_then(|digits| digits.parse::<usize>().ok())
                .ok_or_else(|| {
                    format!(
                        "'{{{inner}}}' 의 형식 지정자 ':{spec}' 는 지원하지 않음 (예: :.0, :.1)"
                    )
                })?;
            (n, Some(p))
        }
        None => (inner, None),
    };
    let (is_item_field, name) = match raw_name.strip_prefix('.') {
        Some(field) => (true, field),
        None => (false, raw_name),
    };
    if name.trim().is_empty() {
        return Err(format!("'{{{inner}}}' 의 값 이름이 비어 있습니다"));
    }
    Ok(Placeholder {
        name: name.to_owned(),
        is_item_field,
        precision,
    })
}

/// 문구 틀에 현재 값과 (있으면) 목록 항목 값을 채워 최종 문자열을 만든다.
#[must_use]
pub fn format_template(template: &str, values: &dyn ValueSource, item: Option<&Row>) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("{{") {
            out.push('{');
            rest = after;
            continue;
        }
        if let Some(after) = rest.strip_prefix("}}") {
            out.push('}');
            rest = after;
            continue;
        }
        if let Some(after_open) = rest.strip_prefix('{')
            && let Some((inner, tail)) = after_open.split_once('}')
        {
            match parse_spec(inner) {
                Ok(ph) => {
                    let val = if ph.is_item_field {
                        item.and_then(|row| row.get(&ph.name)).cloned()
                    } else {
                        values.value(&ph.name)
                    };
                    if let Some(v) = val {
                        out.push_str(&v.format_with(ph.precision));
                    }
                }
                Err(_) => {
                    out.push('{');
                    out.push_str(inner);
                    out.push('}');
                }
            }
            rest = tail;
            continue;
        }
        let mut chars = rest.chars();
        if let Some(ch) = chars.next() {
            out.push(ch);
            rest = chars.as_str();
        }
    }
    out
}

/// 보이기 조건 파싱 결과.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShowExpr<'a> {
    /// `!` 부정 여부.
    pub negated: bool,
    /// 목록 항목 필드 여부 (`.selected` 등).
    pub is_item_field: bool,
    /// 값 이름.
    pub name: &'a str,
}

/// 보이기 조건 문자열을 해석한다 (`"reloading"`, `"!scoped"`, `".selected"`, `"!.selected"`).
#[must_use]
pub fn parse_show(expr: &str) -> Option<ShowExpr<'_>> {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (negated, rest) = match trimmed.strip_prefix('!') {
        Some(r) => (true, r.trim()),
        None => (false, trimmed),
    };
    let (is_item_field, name) = match rest.strip_prefix('.') {
        Some(f) => (true, f.trim()),
        None => (false, rest),
    };
    if name.is_empty() {
        return None;
    }
    Some(ShowExpr {
        negated,
        is_item_field,
        name,
    })
}

/// 보이기 조건을 평가한다. 조건이 `None` 이면 항상 `true`.
#[must_use]
pub fn eval_show(expr: Option<&str>, values: &dyn ValueSource, item: Option<&Row>) -> bool {
    let Some(raw) = expr else {
        return true;
    };
    let Some(parsed) = parse_show(raw) else {
        return true;
    };
    let raw_val = if parsed.is_item_field {
        item.and_then(|row| row.get(parsed.name)).cloned()
    } else {
        values.value(parsed.name)
    };
    let truthy = match raw_val {
        Some(Value::Bool(b)) => b,
        Some(Value::Int(n)) => n != 0,
        Some(Value::Float(f)) => f != 0.0,
        Some(Value::Text(s)) => !s.is_empty(),
        None => false,
    };
    if parsed.negated { !truthy } else { truthy }
}
