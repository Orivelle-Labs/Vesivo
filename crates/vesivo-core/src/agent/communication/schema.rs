use super::*;
use std::collections::HashSet;

const ROLES: &[&str] = &[
    "未设置",
    "老板",
    "直属上级",
    "其他上级",
    "同事",
    "直属下属",
    "其他下属",
    "客户",
    "供应商",
    "合作伙伴",
    "服务方",
    "家人",
    "亲戚",
    "朋友",
    "同学",
    "师长",
    "普通联系人",
    "自定义",
];
const STYLES: &[&str] = &[
    "跟随我的习惯",
    "正式礼貌",
    "自然随和",
    "亲切熟络",
    "简洁直接",
    "委婉沟通",
];

pub(super) fn defaults() -> V {
    json!({"alias":"","never":false,"pron":"自然","role":ROLES[0],"customrole":"",
           "familiar":"未设置","style":STYLES[0],"extra":""})
}

// A salutation is a complete short form of address. Never interpret it as
// a format string, a fragment of a prompt or an instruction to send.
pub(crate) fn valid_salutation(t: &str) -> bool {
    static LABEL: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\A[\p{L}\p{M}\p{N} ·•.'’-]{1,18}\z").unwrap());
    t.trim() == t && t.chars().any(char::is_alphanumeric) && LABEL.is_match(t)
}
fn alias(v: &V) -> bool {
    v.as_str()
        .is_some_and(|x| x.is_empty() || valid_salutation(x))
}
fn hash(v: &V) -> bool {
    s(v).len() == 64
        && s(v)
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}
pub(super) fn profile(p: &V) -> bool {
    static HIDDEN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]").unwrap());
    p.as_object().is_some_and(|o| o.len() == 8)
        && alias(&p["alias"])
        && p["never"].is_boolean()
        && (!yes(&p["never"]) || p["alias"] == "")
        && one_of(&p["pron"], &["自然", "你", "您"])
        && one_of(&p["role"], ROLES)
        && if p["role"] == "自定义" {
            valid_salutation(s(&p["customrole"]))
        } else {
            p["customrole"] == ""
        }
        && one_of(
            &p["familiar"],
            &["未设置", "不熟悉", "一般", "比较熟悉", "非常熟悉"],
        )
        && one_of(&p["style"], STYLES)
        && p["extra"]
            .as_str()
            .is_some_and(|t| t.trim() == t && t.chars().count() <= 120 && !HIDDEN.is_match(t))
}

fn members(v: &V) -> bool {
    let mut keys = HashSet::new();
    (1..=1000).contains(&items(v).len())
        && items(v).iter().all(|entry| {
            entry.as_object().is_some_and(|o| o.len() == 2)
                && hash(&entry["key"])
                && keys.insert(s(&entry["key"]))
                && alias(&entry["alias"])
        })
}

/// Both the native IPC boundary and the worker enforce the exact same union.
pub fn valid_communication_request(method: &str, p: &V) -> bool {
    let Some(fields) = p.as_object() else {
        return false;
    };
    match method {
        "communication.get" => fields.len() == 1 && chat_id(&p["chatId"]),
        "communication.save" => {
            fields.len() == 3
                && chat_id(&p["chatId"])
                && hash(&p["version"])
                && (profile(&p["profile"]) || members(&p["members"]) || yes(&p["clearMembers"]))
        }
        "communication.suggestions" => fields.is_empty(),
        "communication.resolve" => match s(&p["action"]) {
            "confirm" => fields.len() == 3 && hash(&p["id"]) && valid_salutation(s(&p["alias"])),
            "dismiss" => fields.len() == 2 && hash(&p["id"]),
            "undo" => fields.len() == 2 && stable_id(&p["changeId"]),
            _ => false,
        },
        _ => false,
    }
}
