use super::*;

fn model_fields(p: &V) -> V {
    if !schema::profile(p) {
        return V::Null;
    }
    let defaults = schema::defaults();
    let mut out = V::Null;
    for k in ["alias", "never", "pron", "familiar", "style", "extra"] {
        if p[k] != defaults[k] && !untrusted_instruction(s(&p[k])) {
            out[k] = p[k].clone();
        }
    }
    if !actual_role(p).is_empty() && !untrusted_instruction(actual_role(p)) {
        out["role"] = json!(actual_role(p));
    }
    out
}

// Do not turn a task such as “问张三进度” into an instruction to address
// somebody by name. Respect explicit requests for a particular opening.
fn requested(instruction: &str, opening: &str) -> bool {
    const VERBATIM: &[&str] = &[
        "原话",
        "照发",
        "写成",
        "就说",
        "开头",
        "按原文",
        "原样",
        "直接发",
        "就发",
        "这样说",
    ];
    const ADDRESS: &[&str] = &[
        "称呼",
        "叫他",
        "叫她",
        "叫对方",
        "叫作",
        "叫做",
        "直呼",
        "称为",
        "开头用",
        "开头写",
        "喊他",
        "喊她",
    ];
    let positive = |prefix: &str| {
        ![
            "别",
            "不用",
            "不要",
            "不必",
            "避免",
            "别再",
            "不要再",
            "禁止",
            "不许",
            "无需",
            "不要直接",
        ]
        .iter()
        .any(|word| prefix.trim_end().ends_with(word))
    };
    let explicit = |cue: &&str| {
        instruction.match_indices(cue).any(|(offset, word)| {
            let rest = instruction[offset + word.len()..]
                .trim_start_matches([' ', '为', '用', '是', '“', '「', '『', '"', '：', ':']);
            positive(&instruction[..offset])
                && rest.strip_prefix(opening).is_some_and(|s| {
                    s.is_empty()
                        || s.starts_with([
                            '，', ',', '。', '！', '!', '：', ':', '”', '」', '』', '"', ' ',
                        ])
                })
        })
    };
    ADDRESS.iter().any(explicit) || VERBATIM.iter().any(explicit)
}

// Only change a clearly delimited vocative in model output. Do not touch
// owner-edited text, quoted speech, a name in the sentence or a bare name.
fn strip_unwanted_opening(text: &str, name: &str, profile: &V, instruction: &str) -> String {
    const TITLES: &[&str] = &[
        "哥",
        "姐",
        "先生",
        "女士",
        "小姐",
        "兄弟",
        "经理",
        "老师",
        "总",
        "领导",
        "老板",
        "主管",
        "总监",
        "同学",
        "师傅",
        "师父",
        "同事",
        "总经理",
    ];
    const SEPS: &[char] = &['，', ',', '：', ':', '！', '!', '\n'];
    let original = text.trim_start();
    let Some((mut intro, mut rest)) = original
        .split_once(SEPS)
        .or_else(|| original.split_once([' ', '　']))
    else {
        return text.to_owned();
    };
    // In “您好，王晓丽，…” recognize the second segment as the
    // potential vocative. Preserve an ordinary greeting if it is not one.
    if matches!(intro.trim(), "您好" | "你好" | "嗨" | "早上好")
        && let Some((name, body)) = rest.trim_start().split_once(SEPS)
    {
        intro = name;
        rest = body;
    }
    let mut opening = intro.trim();
    for salutation in ["您好", "你好", "早上好", "早安", "Hi ", "Hello "] {
        if let Some(address) = opening.strip_prefix(salutation) {
            opening = address.trim_start();
            break;
        }
    }
    let opening = opening.trim_start_matches('@');
    let greeting = opening
        .strip_suffix("您好")
        .or_else(|| opening.strip_suffix("你好"));
    let address = greeting.unwrap_or(opening).trim();
    let body = rest.trim_start_matches(|c: char| SEPS.contains(&c) || c.is_whitespace());
    if address.is_empty() || body.is_empty() || requested(instruction, address) {
        return text.to_owned();
    }
    let alias = s(&profile["alias"]);
    let continuing = yes(&profile["continuing"]);
    let allowed = !yes(&profile["never"]) && !alias.is_empty() && !continuing;
    if continuing && address == alias {
        return body.to_owned();
    }
    if allowed && address == alias {
        if let Some((second, _)) = body.split_once(SEPS)
            && second.trim() == alias
        {
            return body.to_owned();
        }
        return text.to_owned();
    }
    let personal = name
        .split(['（', '(', '/', '｜'])
        .next()
        .unwrap_or(name)
        .trim();
    let from_name = |x: &str| {
        !personal.is_empty() && !x.is_empty() && (personal.starts_with(x) || personal.ends_with(x))
    };
    let guessed = TITLES.iter().any(|title| {
        address.strip_suffix(title).is_some_and(|prefix| {
            if prefix.is_empty() || from_name(prefix) {
                return true;
            }
            // A model can invent a title even if no person was supplied
            // for a group. Match short vocatives such as 三哥 or 王老师,
            // never a clause like 联系王老师 or a noun like 汇总.
            static SHORT: LazyLock<Regex> = LazyLock::new(|| {
                Regex::new(r"^(?:\p{Han}|欧阳|司马|上官|诸葛|慕容|夏侯|皇甫|尉迟)$").unwrap()
            });
            SHORT.is_match(prefix)
                && !matches!(
                    prefix,
                    "汇" | "各"
                        | "找"
                        | "问"
                        | "请"
                        | "叫"
                        | "和"
                        | "跟"
                        | "给"
                        | "向"
                        | "听"
                        | "见"
                        | "由"
                        | "是"
                        | "有"
                        | "对"
                        | "我"
                        | "你"
                        | "他"
                        | "她"
                        | "让"
                        | "等"
                )
        })
    });
    let duplicate = allowed && address.strip_suffix(alias).is_some_and(from_name);
    let nickname = address
        .strip_prefix(['老', '小', '阿'])
        .is_some_and(from_name)
        || ["工", "主任", "教授", "师兄", "师姐", "同学", "叔叔", "阿姨"]
            .iter()
            .any(|suffix| address.strip_suffix(suffix).is_some_and(from_name));
    if address != name && address != personal && !guessed && !duplicate && !nickname {
        return text.to_owned();
    }
    // Keep a configured opening only where the writer already chose one.
    // A continuing turn or a natural sentence never gains a new prefix.
    if allowed
        && !body.starts_with(alias)
        && alias.chars().count() + 1 + body.chars().count() <= MAX_REPLY_CHARS
    {
        format!("{alias}，{body}")
    } else {
        body.to_owned()
    }
}

fn group_addressee(m: &V, owner: &V) -> bool {
    m["source"] == "peer"
        && m["sender"]["type"] == "user"
        && attendee_id(&m["sender"]["id"])
        && !yes(&m["mentionsAll"])
        && items(&m["mentionOpenIds"])
            .iter()
            .all(|id| *id == owner["userOpenId"])
}

impl Service {
    fn addressed_group_sender(&self, account: &str, id: &str, mid: &str) -> Result<Option<String>> {
        if self.active_key()? != account {
            return Ok(None);
        }
        let Some(start) = self.communication_group_start(&self.agent_chat(id)?)? else {
            return Ok(None);
        };
        let Some(m) = self.list_messages(id, Some(&json!([mid])))?.pop() else {
            return Ok(None);
        };
        Ok((group_addressee(&m, &self.binding()?)
            && !yes(&m["deleted"])
            && !yes(&m["bodyDeleted"])
            && integer(&m["createTimeMs"], start, self.now()))
        .then(|| s(&m["sender"]["id"]).to_owned()))
    }

    // A public directory name is only used locally to spot and remove a
    // direct address. Never introduce a private alias or put a new name in
    // the model context. Only look up the explicitly bound reply target.
    fn recipient_name(&self, account: &str, chat: &V, target: Option<&str>) -> Result<String> {
        if chat["chatType"] == "p2p" {
            return Ok(s(&chat["name"]).trim().to_owned());
        }
        if chat["chatType"] == "group"
            && let Some(mid) = target
            && let Some(peer) = self.addressed_group_sender(account, s(&chat["chatId"]), mid)?
        {
            return Ok(self.contact_names()?.remove(&peer).unwrap_or_default());
        }
        Ok(String::new())
    }

    /// Expose only the active fields for this one recipient. A group never
    /// consults the private profile, even if its sender has a known identity.
    pub(in crate::agent) fn communication_context(
        &self,
        account: &str,
        id: &str,
        message_id: Option<&str>,
    ) -> Result<V> {
        let Some(chat) = self.communication_chat(account, id)? else {
            return Ok(V::Null);
        };
        let record = self.aget(&setting_key(account, &chat), V::Null)?;
        if chat["chatType"] == "p2p" {
            return Ok(model_fields(&record["profile"]));
        }
        let Some(mid) = message_id.filter(|_| record["members"].is_object()) else {
            return Ok(V::Null);
        };
        let Some(sender) = self.addressed_group_sender(account, id, mid)? else {
            return Ok(V::Null);
        };
        let alias = s(&record["members"][member_key(account, id, &sender)]);
        Ok(
            if valid_salutation(alias) && !untrusted_instruction(alias) {
                json!({"alias":alias})
            } else {
                V::Null
            },
        )
    }

    pub(in crate::agent) fn reply_communication(
        &self,
        t: &V,
        sources: &[&V],
        messages: &[V],
    ) -> Result<V> {
        let id = t["rewrite"]["target"]
            .as_str()
            .or_else(|| latest(t).as_str());
        let mut context = self.communication_context(s(&t["accountKey"]), s(&t["chatId"]), id)?;
        if context.is_null() {
            return Ok(context);
        }
        let Some(peer) = self.communication_recipient(s(&t["accountKey"]), s(&t["chatId"]))? else {
            // A reply may combine several incoming messages. An earlier @ of
            // somebody else matters even when the last one mentions only us.
            let owner = self.binding()?;
            let single = sources
                .iter()
                .find(|m| m["messageId"].as_str() == id)
                .is_some_and(|target| {
                    sources.iter().all(|m| {
                        m["sender"]["id"] == target["sender"]["id"] && group_addressee(m, &owner)
                    }) && items(&t["source"]["messageIds"])
                        .iter()
                        .all(|mid| sources.iter().any(|m| m["messageId"] == *mid))
                });
            return Ok(if single { context } else { V::Null });
        };
        allow(
            sources.iter().all(|m| {
                m["source"] != "peer"
                    || (m["sender"]["type"] == "user" && m["sender"]["id"] == peer)
            }),
            "来信人与当前联系人不一致，请核对会话。",
        )?;
        // This transcript was already checked for read scope and topic.
        // The addressee is clear in a direct chat. Do not use an unrelated
        // group participant's recent greeting as evidence about this turn.
        if let Some(alias) = context["alias"].as_str()
            && let Some(at) = sources.iter().map(|m| n(&m["createTimeMs"])).max()
            && messages.iter().any(|m| {
                one_of(&m["source"], &["agent_echo", "self_unattributed"])
                    && !yes(&m["baseline"])
                    && (0..30 * 60_000).contains(&(at - n(&m["createTimeMs"])))
                    && s(&m["text"])
                        .trim_start()
                        .strip_prefix(alias)
                        .is_some_and(|rest| rest.starts_with(['，', ',', '：', ':', '！', '!']))
            })
        {
            context["continuing"] = json!(true);
        }
        Ok(context)
    }

    pub(in crate::agent) fn polish_generated_salutation(
        &self,
        account: &str,
        id: &str,
        message_id: Option<&str>,
        text: &str,
        owner_instruction: &str,
    ) -> Result<String> {
        let Some(chat) = self.communication_chat(account, id)? else {
            return Ok(text.to_owned());
        };
        let profile = self.communication_context(account, id, message_id)?;
        let name = self.recipient_name(account, &chat, message_id)?;
        Ok(strip_unwanted_opening(
            text,
            &name,
            &profile,
            owner_instruction,
        ))
    }

    // Normalize before the existing fact review and automatic-send digest.
    // Only the model's new reply is considered, never a human edit.
    pub(in crate::agent) fn polish_reply(
        &self,
        t: &V,
        history: &V,
        message: &mut V,
        draft: bool,
    ) -> Result<()> {
        let account = s(&t["accountKey"]);
        let chat = s(&t["chatId"]);
        let calls = items(&message["toolCalls"]);
        if calls.is_empty() {
            if !draft || !reply_choice(message)?.is_null() {
                return Ok(());
            }
        } else if !calls
            .iter()
            .any(|call| call["name"] == "messages_reply" && call["arguments"]["chatId"] == chat)
        {
            return Ok(());
        }
        // Use the same scoped projection as the writer. Re-querying a single
        // message here could introduce an alias withheld on a multi-party turn.
        let source = parse(s(&history[1]["content"]))?;
        let identity = self.communication_chat(account, chat)?.unwrap_or_default();
        let direct = identity["chatType"] == "p2p";
        let name = self.recipient_name(account, &identity, source["latestMessageId"].as_str())?;
        let mut instruction = s(&t["ownerNote"]).to_owned();
        if let Some(revision) = t["rewrite"]["instruction"].as_str() {
            instruction.push(' ');
            instruction.push_str(revision);
        } else if owner_decision::owner_instruction(t) {
            instruction.push(' ');
            instruction.push_str(s(&t["instruction"]));
        }
        let polish = |value: &mut V, target: Option<&str>| -> Result<()> {
            if valid_reply_text(value) {
                let (name, profile) = if direct || target == source["latestMessageId"].as_str() {
                    (name.as_str(), &source["communication"])
                } else {
                    ("", &V::Null)
                };
                let new = strip_unwanted_opening(no_marker(value), name, profile, &instruction);
                if new != no_marker(value) && valid_reply_text(&json!(new)) {
                    *value = json!(new);
                }
            }
            Ok(())
        };
        let target = t["rewrite"]["target"]
            .as_str()
            .or_else(|| latest(t).as_str());
        if draft && items(&message["toolCalls"]).is_empty() {
            polish(&mut message["content"], target)?;
        }
        for call in message
            .get_mut("toolCalls")
            .and_then(V::as_array_mut)
            .into_iter()
            .flatten()
        {
            if call["name"] == "messages_reply" && call["arguments"]["chatId"] == chat {
                let args = &mut call["arguments"];
                let mid = args["parentMessageId"]
                    .as_str()
                    .or(target)
                    .map(str::to_owned);
                polish(&mut args["text"], mid.as_deref())?;
            }
        }
        Ok(())
    }
}
