//! Review drafts contain one reply target, scoped writing preferences and a bounded transcript.
use super::*;
use crate::learning::model_note;

pub(super) fn draft_context(t: &mut V, context: Context, grant: &V, owner: &str) -> Result<V> {
    let Context {
        chat,
        messages,
        ids,
        available: memories,
        communication,
        history,
    } = context;
    let chat_type = &chat["chatType"];
    let mut thread: Vec<_> = messages
        .iter()
        .filter(|m| {
            m["chatId"] == t["chatId"]
                && !yes(&m["baseline"])
                && m["source"] != "system"
                && n(&m["createTimeMs"]) > n(&grant["approvedAtMs"])
                && !s(&m["text"]).trim().is_empty()
        })
        .collect();
    let end = thread
        .iter()
        .rposition(|m| has(ids, &m["messageId"]))
        .ok_or_else(|| Error::new("permission", "来信已不可用，请核对会话。"))?;
    allow(
        thread.iter().any(|m| m["messageId"] == *latest(t)),
        "来信已不可用，请核对会话。",
    )?;
    thread.truncate(end + 1);
    let (current, background): (Vec<_>, Vec<_>) = thread
        .iter()
        .copied()
        .partition(|m| has(ids, &m["messageId"]));
    let target = t["rewrite"].get("target").unwrap_or_else(|| latest(t));
    let window = reply_window(&current, background, 4, target, &t["ownerReactions"]);
    let kept: std::collections::HashSet<_> = window.iter().map(|m| s(&m["messageId"])).collect();
    let mut images_seen = 0;
    let mut chosen = vec![];
    let mut selected = vec![];
    for m in thread {
        let before = images_seen;
        images_seen += vision::count(m);
        if !kept.contains(s(&m["messageId"])) {
            continue;
        }
        chosen.push(m);
        let mut line = json!({"messageId":m["messageId"],"current":has(ids,&m["messageId"]),"source":m["source"]});
        if yes(&m["mentionsAll"]) {
            line["mentionsAll"] = json!(true);
        }
        if (current.len() > 16 || window.len() == 16) && images_seen > 0 {
            line["imagesBefore"] = json!(before);
        }
        selected.push(line);
    }
    add_relationships(&chosen, &mut selected, owner);
    context_ids(t, selected.iter());
    let historical_image = chosen.iter().zip(&selected).any(|(m, line)| {
        m["msgType"] == "post" && !yes(&line["current"]) && s(&line["text"]).contains("[图片]")
    });
    reactions::annotate(t, &mut selected);
    let mut data =
        json!({"conversationId":t["chatId"],"chatType":chat_type,"latestMessageId":latest(t)});
    if !communication.is_null() {
        data["communication"] = communication;
    }
    owner_decision::mark_human_scope(t, &mut data);
    history.attach(&mut data, &mut selected);
    extend(
        &mut data,
        super::selected(t, &["ownerQuestion", "priorOwnerAnswers"]),
    );
    if let Some(revision) = t.get("rewrite") {
        data["latestMessageId"] = revision["target"].clone();
        data["previousDraft"] = json!(no_marker(&revision["text"]));
        if n(&revision["answerCount"]) > 0 {
            data["rewriteInstruction"] = revision["instruction"].clone();
            data["ownerNote"] = t["ownerNote"].clone();
        } else {
            data["ownerNote"] = revision["instruction"].clone();
            if let Some(note) = t.get("ownerNote") {
                data["priorOwnerNote"] = note.clone();
            }
        }
    } else if let Some(note) = t.get("ownerNote") {
        data["ownerNote"] = note.clone()
    }
    if owner_facts::answered(t) {
        data["answeredFact"] = json!(true);
    }
    let mut preferences = vec![];
    let mut references = vec![];
    for m in reply_memories(&memories, &selected, t, 3) {
        if reference(m) {
            references.push(model_note(m, &reference_excerpt(s(&m["text"]))));
        } else {
            preferences.push(model_note(m, &excerpt(s(&m["text"]), 320)));
        }
    }
    data["preferences"] = json!(preferences);
    if !references.is_empty() {
        data["references"] = V::Array(references);
    }
    let prompt = prompts::draft(t, &data, &selected, historical_image, items(ids).len() > 1);
    let mut order: Vec<_> = (0..selected.len()).collect();
    order.sort_by_key(|&i| width(s(&selected[i]["text"])));
    let mut remaining = 4800;
    let mut limits = vec![0; selected.len()];
    for (i, index) in order.into_iter().enumerate() {
        let size = width(s(&selected[index]["text"])).min(remaining / (selected.len() - i));
        limits[index] = size;
        remaining -= size;
    }
    let tool = tools(Some("messages_reply"));
    let mut scale = 1;
    loop {
        let mut parts = selected.clone();
        for (index, m) in parts.iter_mut().enumerate() {
            let limit = 16.max(limits[index] / scale);
            if width(s(&m["text"])) > limit {
                m["text"] = json!(excerpt(s(&m["text"]), limit));
                m["truncated"] = json!(true);
            }
        }
        let minimal = parts.iter().all(|m| width(s(&m["text"])) <= 16);
        data["messages"] = V::Array(parts);
        let input =
            json!([{"role":"system","content":prompt},{"role":"user","content":data.to_string()}]);
        if input_fits(&input, &tool, MODEL_BYTES) {
            return Ok(input);
        }
        allow(!minimal, BUDGET_MESSAGE)?;
        scale *= 2;
    }
}
