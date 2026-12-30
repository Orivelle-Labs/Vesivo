//! An owner-provided address is a local lookup hint. Never use the peer's
//! words, the task title, a relationship inferred by a model or the notes
//! field as a selector. Resolve only against the already authorized scopes.
use super::*;

pub(super) fn named(text: &str, name: &str) -> bool {
    if name.chars().count() < 2 {
        return false;
    }
    // "ops" is not a reference to an Ops chat when it occurs in "DevOps".
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    text.match_indices(name).any(|(start, _)| {
        !(name.starts_with(word) && text[..start].ends_with(word)
            || name.ends_with(word) && text[start + name.len()..].starts_with(word))
    })
}

fn calls(text: &str, label: &str) -> bool {
    let label = label.trim().to_lowercase();
    if label.is_empty() || untrusted_instruction(&label) {
        return false;
    }
    // In particular, “跟进客户反馈” does not nominate a customer. A title
    // may be a single character; only accept it in an addressee position.
    text.match_indices(&label).any(|(start, _)| {
        let before = text[..start].trim_end();
        let after = text[start + label.len()..].trim_start();
        if label.ends_with(|c: char| c.is_ascii_alphanumeric())
            && after.len() == text[start + label.len()..].len()
            && after.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
        {
            return false;
        }
        let before = before.strip_suffix("我的").unwrap_or(before).trim_end();
        let before = before.strip_suffix("一下").unwrap_or(before).trim_end();
        let explicit = [
            "问", "问下", "向", "请", "请教", "找", "找下", "给", "跟", "和", "与", "联系", "通知",
            "告知", "催", "提醒", "发给", "让", "约", "叫", "转告", "咨询", "告诉", "、", "或",
            "还有",
        ]
        .iter()
        .any(|verb| before.ends_with(verb));
        if explicit {
            return true;
        }
        (before.is_empty() || before.ends_with(['，', ',', '：', ':', '。', '\n']))
            && (after.is_empty()
                || after.starts_with(['，', ',', '：', ':', '。'])
                || [
                    "确认",
                    "沟通",
                    "请假",
                    "今天",
                    "明天",
                    "后天",
                    "现在",
                    "有空",
                    "是否",
                    "能否",
                    "那边",
                    "有没有",
                    "方便",
                ]
                .iter()
                .any(|verb| after.starts_with(verb)))
    })
}

fn profile_match(text: &str, profile: &V) -> bool {
    if !yes(&profile["never"]) && calls(text, s(&profile["alias"])) {
        return true;
    }
    let role = s(&profile["role"]);
    let other: &[&str] = match role {
        "自定义" => return calls(text, s(&profile["customrole"])),
        "" | "未设置" | "普通联系人" => return false,
        "直属上级" => &[
            "上级",
            "领导",
            "直属领导",
            "直属主管",
            "直接上级",
            "主管",
            "上司",
        ],
        "其他上级" | "老板" => &["领导", "上级"],
        "直属下属" | "其他下属" => &["下属"],
        "师长" => &["老师"],
        _ => &[],
    };
    calls(text, role) || other.iter().any(|word| calls(text, word))
}

pub(super) fn addressed(
    scopes: &HashMap<String, Scope>,
    profiles: &HashMap<String, V>,
    instruction: &str,
) -> HashSet<String> {
    let text = instruction.trim().to_lowercase();
    profiles
        .iter()
        .filter_map(|(id, profile)| {
            let scope = scopes.get(id)?;
            (scope.chat["chatType"] == "p2p"
                && !untrusted_instruction(s(&scope.chat["name"]))
                && profile_match(&text, profile))
            .then(|| id.clone())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_owner_address_forms_match_and_never_use_free_text() {
        let leader = json!({"role":"直属上级","alias":"三哥","extra":"找老板、问客户"});
        for goal in [
            "跟直属领导请个假",
            "帮我问问三哥明天方便吗",
            "请你帮我跟我的主管确认",
            "联系一下直属上级",
            "三哥，下午聊聊？",
        ] {
            assert!(profile_match(goal, &leader), "{goal}");
        }
        for goal in [
            "帮我问老板",
            "向客户确认",
            "问下其他上级",
            "跟研发确认领导的要求",
        ] {
            assert!(!profile_match(goal, &leader), "{goal}");
        }
        assert!(profile_match("问姐要下时间", &json!({"alias":"姐"})));
        assert!(!profile_match(
            "问姐姐的同事什么时候方便",
            &json!({"alias":"姐","never":true})
        ));
        assert!(!profile_match("跟进客户反馈", &json!({"role":"客户"})));
        assert!(profile_match(
            "问我的项目负责人",
            &json!({"role":"自定义","customrole":"项目负责人"})
        ));
        assert!(!profile_match("请 devops 确认", &json!({"alias":"ops"})));
    }
}
