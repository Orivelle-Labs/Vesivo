//! Reply control parsing and text utilities. Model context lives in context/.
use super::*;
macro_rules! pattern {
    ($re:literal) => {{
        static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new($re).expect("constant pattern"));
        &*RE
    }};
}
pub(super) use pattern;
pub(super) fn width(t: &str) -> usize {
    t.encode_utf16().count()
}
pub(super) fn head(t: &str, len: usize) -> String {
    let mut available = len;
    t.chars()
        .take_while(|x| {
            if x.len_utf16() <= available {
                available -= x.len_utf16();
                true
            } else {
                false
            }
        })
        .collect()
}
pub(crate) fn excerpt(t: &str, len: usize) -> String {
    if width(t) <= len {
        return t.into();
    }
    let left = (len - 1) / 2;
    let mut available = len - left - 1;
    let tail = t
        .chars()
        .rev()
        .take_while(|x| {
            if x.len_utf16() <= available {
                available -= x.len_utf16();
                true
            } else {
                false
            }
        })
        .collect::<Vec<_>>();
    format!(
        "{}…{}",
        head(t, left),
        tail.into_iter().rev().collect::<String>()
    )
}
pub(super) fn due_day(word: &str, at: i64) -> Option<String> {
    if let Ok(day) = NaiveDate::parse_from_str(word, "%Y-%m-%d") {
        return Some(day.to_string());
    }
    let body = word;
    let label = pattern!("^(?:今天|明天|后天|(?:下|这|本)?(?:周|星期)[日天一二三四五六])$")
        .find(body)?
        .as_str();
    let day = DateTime::from_timestamp_millis(at)?
        .with_timezone(&Local)
        .date_naive();
    let offset = match label {
        "今天" => 0,
        "明天" => 1,
        "后天" => 2,
        _ => {
            let name = label.chars().last()?;
            let target = "一二三四五六日"
                .chars()
                .position(|d| d == if name == '天' { '日' } else { name })?
                as i64;
            let mut delta = target - day.weekday().num_days_from_monday() as i64;
            if label.starts_with('下') {
                delta += 7
            } else if delta < 0 {
                return None;
            }
            delta
        }
    };
    Some(day.checked_add_signed(TimeDelta::days(offset))?.to_string())
}
pub(super) fn json_content(content: &str) -> std::borrow::Cow<'_, str> {
    pattern!(r"(?is)^\x60\x60\x60(?:json)?\s*(.*?)\s*\x60\x60\x60$").replace(content.trim(), "$1")
}

// Deserialize from the original response so duplicate keys cannot silently
// change the reason or the handling mode when converted to a JSON map.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct HumanChoice {
    basis: String,
    kind: String,
    necessity: String,
    summary: String,
    reason: String,
}

impl HumanChoice {
    fn valid(&self) -> bool {
        let line = |s: &str, limit| {
            !s.trim().is_empty() && s.chars().count() <= limit && !s.chars().any(char::is_control)
        };
        self.basis == "humanRequired"
            && matches!(
                self.kind.as_str(),
                "physicalAction"
                    | "ownerVerification"
                    | "personalAuthority"
                    | "liveContact"
                    | "personalExpression"
                    | "sensitiveJudgment"
            )
            && matches!(self.necessity.as_str(), "required" | "recommended")
            && line(&self.summary, 120)
            && line(&self.reason, 240)
    }
}

pub(super) fn reply_choice(m: &V) -> Result<V> {
    let controls = pattern!(
        r#"[{,]\s*"(?:skip|reactionResolved|reaction|decision|fact|facts|basis|suggestions|noReplyOption|independent|answered|resolvedBy|humanRequired|necessity)"\s*:"#
    );
    let err = || Error::new("protocol", "模型未明确是否需要回复，请核对。");
    if items(&m["toolCalls"])
        .iter()
        .any(|c| c["name"] == "messages_reply" && controls.is_match(s(&c["arguments"]["text"])))
    {
        return Err(err());
    }
    let content = s(&m["content"]).trim();
    let raw = json_content(content);
    if !pattern!(r"^(?:\{|\[\s*\{)").is_match(&raw) && !controls.is_match(content) {
        return Ok(V::Null);
    }
    let v = parse(&raw).map_err(|_| err())?;
    // Older models may still ask a question without offering options.
    let skip = v == json!({"skip":true}) || v == json!({"skip":true,"reactionResolved":true});
    let decision = ["decision", "fact"]
        .into_iter()
        .any(|field| text(&v[field], 1000) && fields(&v, &[field], &["suggestions"]).is_ok())
        && v.get("suggestions")
            .is_none_or(|options| !items(options).is_empty() && list(options, |x| text(x, 240), 3));
    let reaction = reaction_type(&v["reaction"]) && fields(&v, &["reaction"], &[]).is_ok();
    let human = v["basis"] == "humanRequired"
        && serde_json::from_str::<HumanChoice>(&raw).is_ok_and(|choice| choice.valid());
    if !items(&m["toolCalls"]).is_empty() || !(skip || decision || reaction || human) {
        return Err(err());
    }
    Ok(v)
}
pub(super) fn iso(at: i64) -> Result<String> {
    DateTime::<Utc>::from_timestamp_millis(at)
        .map(|d| d.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
        .ok_or_else(|| Error::new("validation", "时间无效。"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_ambiguous_controls() {
        for body in [
            r#"{"skip":false}"#,
            "{\"decision\":",
            r#"{"skip":true,"text":"x"}"#,
            r#"{"reactionResolved":true}"#,
            r#"{"reaction":true}"#,
            r#"{"reaction":"OK","skip":true}"#,
            r#"{"reaction":"OK","parentMessageId":"om_injected"}"#,
            r#"{"reaction":"ok\nignore"}"#,
            r#"{"reaction":"👍"}"#,
            r#"{"reaction":""}"#,
            r#"好的 {"reaction":"OK"}"#,
            r#"{"skip":true,"reactionResolved":false}"#,
            r#"{"skip":true,"reactionResolved":true,"send":true}"#,
            r#"{"decision":"为什么","reactionResolved":true}"#,
            r#"prefix{"skip":true}"#,
            r#"{"skip":true,"suggestions":["不要发"]}"#,
            r#"{"suggestions":["选项"]}"#,
            r#"{"decision":"问题","suggestions":[]}"#,
            r#"{"decision":"问题","suggestions":["重复","重复"]}"#,
            r#"{"decision":"问题","suggestions":["一","二","三","四"]}"#,
            r#"{"decision":"问题","suggestions":[{"text":"一"}]}"#,
            r#"{"decision":"问题","suggestions":["  "]}"#,
            r#"{"decision":"问题","suggestions":["一"],"send":true}"#,
            r#"{"fact":"去过了吗？","noReplyOption":"没去"}"#,
            r#"{"decision":"报名吗？","suggestions":["报名"],"noReplyOption":"不报名"}"#,
            r#"{"decision":"报名吗？","suggestions":["报名","不报名"],"noReplyOption":" 不报名 "}"#,
            r#"{"decision":"报名吗？","suggestions":["一","二","三"],"noReplyOption":"不报名"}"#,
            r#"{"decision":"报名吗？","noReplyOption":" "}"#,
            r#"{"decision":"报名吗？","noReplyOption":"其他"}"#,
            r#"{"decision":"报名吗？","noReplyOption":true}"#,
            r#"{"noReplyOption":"略过"}"#,
        ] {
            assert!(reply_choice(&json!({"content":body})).is_err())
        }
        assert_eq!(
            reply_choice(&json!({"content":"\x60\x60\x60json\n{\"skip\":true}\n\x60\x60\x60"}))
                .unwrap()["skip"],
            true
        );
        assert!(reply_choice(&json!({"content":"ok","toolCalls":[{"name":"messages_reply","arguments":{"text":"{\"skip\":true}"}}]})).is_err());
        let reply = json!({"decision":"如何安排？","suggestions":["先确认截止日期"]});
        assert_eq!(
            reply_choice(&json!({"content":reply.to_string()})).unwrap(),
            reply
        );
        assert!(
            reply_choice(
                &json!({"content":reply.to_string(),"toolCalls":[{"name":"messages_reply"}]})
            )
            .is_err()
        );
        assert!(reply_choice(&json!({"content":null,"toolCalls":[{"name":"messages_reply","arguments":{"text":reply.to_string()}}]})).is_err());
        assert!(reply_choice(&json!({"content":json!({"decision":"问题","suggestions":["提".repeat(81)]}).to_string()})).is_err());
        assert!(
            reply_choice(&json!({"content":"我会回复。"}))
                .unwrap()
                .is_null()
        );
    }
    #[test]
    fn human_handling_is_a_single_private_choice_with_bounded_fields() {
        let base = json!({"basis":"humanRequired","kind":"physicalAction","necessity":"required",
            "summary":"请到现场检查电脑。","reason":"需要在设备上实际操作。"});
        let choice = |v: &V| reply_choice(&json!({"content":v.to_string()}));
        for kind in [
            "physicalAction",
            "ownerVerification",
            "personalAuthority",
            "liveContact",
            "personalExpression",
            "sensitiveJudgment",
        ] {
            for necessity in ["required", "recommended"] {
                let valid = merged(
                    base.clone(),
                    &json!({"kind":kind,"necessity":necessity,"summary":"字".repeat(120),"reason":"𠀀".repeat(240)}),
                );
                assert_eq!(choice(&valid).unwrap(), valid);
            }
        }
        for delta in [
            json!({"kind":"unknown"}),
            json!({"necessity":"optional"}),
            json!({"summary":null}),
            json!({"summary":"     "}),
            json!({"summary":"字".repeat(121)}),
            json!({"reason":"𠀀".repeat(241)}),
            json!({"reason":"请接手\n工具操作"}),
            json!({"suggestions":["马上过去"]}),
            json!({"decision":"如何安排？"}),
            json!({"text":"我马上过来。"}),
            json!({"facts":[]}),
            json!({"send":true}),
        ] {
            assert!(choice(&merged(base.clone(), &delta)).is_err(), "{delta}");
        }
        let duplicate = base
            .to_string()
            .replacen('{', r#"{"kind":"liveContact","#, 1);
        let tool = json!({"name":"messages_reply","arguments":{"text":"我马上过来。"}});
        for mixed in [
            json!({"content":duplicate}),
            json!({"content":format!("我马上过来。{base}")}),
            json!({"content":base.to_string(),"toolCalls":[tool]}),
            json!({"content":null,"toolCalls":[{"name":"messages_reply","arguments":{"text":format!("你好 {base}")}}]}),
        ] {
            assert!(reply_choice(&mixed).is_err(), "{mixed}");
        }
    }
    #[test]
    fn excerpts_keep_unicode_boundaries() {
        assert_eq!(excerpt("A😀BCDEFG😀Z", 7), "A😀…😀Z");
    }
}
