use super::*;
fn latest_exception(approval: &V, now: i64) -> bool {
    approval["status"] == "approved" && n(&approval["expiresAtMs"]) > now
}
fn snippet(text: &str, terms: &[&str]) -> Option<(usize, String)> {
    // The existing search ranks by matched term count and slices the original
    // document using UTF-16 positions from its lower-cased text.
    let lower = text.to_lowercase();
    let hits: Vec<_> = terms.iter().filter_map(|term| lower.find(term)).collect();
    let at = lower[..*hits.iter().min()?].encode_utf16().count();
    let excerpt: Vec<_> = text
        .encode_utf16()
        .skip(at.saturating_sub(160))
        .take(at.min(160) + 1200)
        .collect();
    Some((hits.len(), String::from_utf16_lossy(&excerpt)))
}

impl Service {
    pub(crate) fn tools_init(&self) -> Result<()> {
        self.db.execute_batch("CREATE TABLE IF NOT EXISTS agent_document_access(account_key TEXT NOT NULL,task_id TEXT NOT NULL,document_id TEXT NOT NULL,content_sha TEXT NOT NULL,PRIMARY KEY(account_key,task_id,document_id));
            CREATE TABLE IF NOT EXISTS agent_calendar_operations(account_key TEXT NOT NULL,operation_id TEXT NOT NULL,business_key TEXT NOT NULL,params_json TEXT NOT NULL,params_sha TEXT NOT NULL,idempotency_key TEXT NOT NULL,event_id TEXT,event_status TEXT NOT NULL,invite_status TEXT NOT NULL,created_ms INTEGER NOT NULL,updated_ms INTEGER NOT NULL,PRIMARY KEY(account_key,operation_id),UNIQUE(account_key,business_key));
            UPDATE agent_calendar_operations SET event_status='unknown' WHERE event_status='executing';
            UPDATE agent_calendar_operations SET invite_status='unknown' WHERE invite_status='executing';")?;
        Ok(())
    }
    pub(crate) fn cleanup_tools(&self, erase: bool) -> Result<()> {
        self.atomic(||{
            self.db.execute("DELETE FROM agent_document_access",[])?;
            if erase{
                self.db.execute("DELETE FROM agent_calendar_operations",[])?;
                return Ok(());
            }
            let mut stmt=self.db.prepare("SELECT account_key,operation_id,params_json,event_id FROM agent_calendar_operations")?;
            let rows=stmt.query_map([],|r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,Option<String>>(3)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
            for (account,operation,raw,event) in rows{
                let p=parse(&raw)?;
                if yes(&p["bodyDeleted"]){continue;}
                let redacted=json!({"bodyDeleted":true,"summarySha256":sha256(json!(s(&p["summary"])).to_string()),"calendarId":p["calendarId"],"startTime":p["startTime"],"endTime":p["endTime"],"timeZone":p["timeZone"],"attendeeIds":p["attendeeIds"],"eventId":event});
                self.db.execute("UPDATE agent_calendar_operations SET params_json=? WHERE account_key=? AND operation_id=?",params![redacted.to_string(),account,operation])?;
            }
            Ok(())
        })
    }
    pub(crate) fn external_tool(&mut self, name: &str, args: &V, ctx: &V) -> Result<V> {
        match name {
            "messages_reply" | "messages_reconcile" => self.message_tool(name, args, ctx),
            "messages_react" | "messages_react_reconcile" => self.reaction_tool(name, args, ctx),
            "documents_search" => self.search_documents(args, ctx),
            "documents_read" => self.read_document(s(&args["documentId"]), ctx),
            "calendar_free_busy" => self.calendar_free_busy(args, ctx),
            "calendar_create" => self.calendar_create(args, ctx),
            "calendar_reconcile" => self.calendar_reconcile(args, ctx),
            _ => Err(safe_error("unsupported")),
        }
    }
    pub(crate) fn check_tool(&self, ctx: &V, action: Option<&str>, scopes: &[&str]) -> Result<()> {
        let verified = self.agent_recheck(ctx)?;
        if ctx["toolName"] == "messages_react"
            && (verified["approval"] != ctx["approval"] || !verified["automatic"].is_null())
        {
            return Err(safe_error("permission"));
        }
        let policy = &ctx["policy"];
        let task = &ctx["task"];
        let current = &verified["policy"];
        let now = self.now();
        if self.cancelled()
            || self.sleeping
            || self.maintenance
            || self.paused
            || !self.verified_connection()
            || task["accountKey"] != self.active_key()?
            || policy["accountKey"] != task["accountKey"]
            || policy["chatId"] != task["chatId"]
            || policy["policyId"] != current["policyId"]
            || policy["version"] != current["version"]
            || policy["enabled"] != true
            || yes(&policy["revoked"])
            || action == Some("reply")
                && (topic::taken_over(policy, task) || topic::taken_over(current, task))
            || deadline(policy) <= now
            || policy["modelConsent"] != true
            || policy["modelFingerprint"] != self.model["fingerprint"]
        {
            return fail("permission", "当前账号、代理许可或运行状态已变化。");
        }
        if !self.chats()?.iter().any(|chat| {
            chat["chatId"] == policy["chatId"]
                && yes(&chat["selected"])
                && yes(&chat["selectable"])
                && chat["decision"] == "allowed"
                && !yes(&chat["paused"])
                && (chat["expiresAtMs"].is_null() || n(&chat["expiresAtMs"]) > now)
        }) {
            return fail("permission", "此会话已停止代理动作。");
        }
        if action.is_some_and(|a| !contains(&policy["actions"], a))
            && !latest_exception(&verified["approval"], now)
        {
            return fail("permission", "本次动作超出当前策略。");
        }
        if !scopes.is_empty()
            && !scopes
                .iter()
                .any(|scope| contains(&self.connection["scopeGranted"], scope))
        {
            return fail("permission", "飞书尚未授予此项能力。");
        }
        Ok(())
    }
    fn document_allowed(&self, id: &str, ctx: &V) -> Result<()> {
        self.check_tool(
            ctx,
            Some("search_documents"),
            &["docx:document:readonly", "docx:document"],
        )?;
        let source = s(&ctx["policy"]["documentSources"][id]);
        if !contains(&ctx["policy"]["documentIds"], id) || !valid_document_source(id, source) {
            return fail("permission", "文档不在本人选定的资料范围内。");
        }
        if wiki_source_node(source).is_some() {
            self.check_tool(ctx, Some("search_documents"), &["wiki:node:read"])?;
        }
        Ok(())
    }
    fn read_document(&self, id: &str, ctx: &V) -> Result<V> {
        self.document_allowed(id, ctx)?;
        let url = s(&ctx["policy"]["documentSources"][id]);
        if wiki_source_node(url).is_some() {
            let resolution = self.wiki_request(url)?;
            self.document_allowed(id, ctx)?;
            if resolution["ok"] != true {
                return Ok(resolution);
            }
            if resolution["data"]["documentId"] != id {
                return Ok(denied("permission"));
            }
        }
        let p = json!({"documentId":id});
        let meta = self.cli("documentMeta", &p)?;
        self.document_allowed(id, ctx)?;
        if meta["ok"] != true {
            return Ok(meta);
        }
        let d = &meta["data"];
        if d["documentId"] != id
            || !d["title"].is_string()
            || s(&d["title"]).encode_utf16().count() > 1000
        {
            return Ok(denied("protocol"));
        }
        let body = self.cli("documentBody", &p)?;
        self.document_allowed(id, ctx)?;
        if body["ok"] != true {
            return Ok(body);
        }
        let content = &body["data"]["content"];
        if !content.is_string() || s(content).encode_utf16().count() > 24000 {
            return Ok(denied("unsupported"));
        }
        // Unlike general string hashes the legacy tool journal hashed the
        // JSON-quoted string, including both double quotes.
        self.db.execute("INSERT INTO agent_document_access VALUES (?,?,?,?) ON CONFLICT(account_key,task_id,document_id) DO UPDATE SET content_sha=excluded.content_sha",
            params![s(&ctx["task"]["accountKey"]),s(&ctx["task"]["taskId"]),id,sha256(content.to_string())])?;
        Ok(
            json!({"ok":true,"kind":"success","identity":"user","data":{"documentId":id,"sourceUrl":url,"title":d["title"],"revision":d["revision"],"text":content},"evidence":{"documentId":id,"sourceUrl":url,"revision":d["revision"]}}),
        )
    }
    fn search_documents(&self, args: &V, ctx: &V) -> Result<V> {
        let query = s(&args["query"]);
        let ids = items(&args["documentIds"]);
        let mut seen = HashSet::new();
        if query.trim().is_empty()
            || query.encode_utf16().count() > 300
            || !(1..=10).contains(&ids.len())
            || ids.iter().any(|id| !seen.insert(s(id)))
        {
            return Ok(denied("validation"));
        }
        for id in ids {
            self.document_allowed(s(id), ctx)?;
        }
        let lower = query.to_lowercase();
        let terms = lower.split_whitespace().collect::<Vec<_>>();
        let mut found = Vec::new();
        for id in ids {
            let doc = self.read_document(s(id), ctx)?;
            if doc["ok"] != true {
                return Ok(doc);
            }
            let d = &doc["data"];
            if let Some((score, excerpt)) = snippet(s(&d["text"]), &terms) {
                found.push(json!({"documentId":id,"title":d["title"],"sourceUrl":d["sourceUrl"],"revision":d["revision"],"score":score,"excerpt":excerpt}));
            }
        }
        found.sort_by_key(|v| -n(&v["score"]));
        let keys = |key: &str| found.iter().map(|v| &v[key]).collect::<Vec<_>>();
        Ok(
            json!({"ok":true,"data":{"items":found,"searched":ids.len(),"scope":"selected_docx_bodies"},"evidence":{"documentIds":keys("documentId"),"sourceUrls":keys("sourceUrl")}}),
        )
    }
    pub(crate) fn check_reply(&self, args: &V, ctx: &V) -> Result<()> {
        self.check_tool(ctx, Some("reply"), &["im:message.send_as_user"])?;
        let task = &ctx["task"];
        let p = &ctx["policy"];
        let text = s(&args["text"]);
        let sources = &args["sourceDocumentIds"];
        if args["chatId"] != task["chatId"]
            || !crate::valid_reply_text(&args["text"])
            || !sources.is_array()
        {
            return fail("permission", "回复目标或正文范围无效。");
        }
        let mut stmt = self.db.prepare(
            "SELECT document_id FROM agent_document_access WHERE account_key=? AND task_id=?",
        )?;
        let read = stmt
            .query_map(params![s(&task["accountKey"]), s(&task["taskId"])], |row| {
                row.get::<_, String>(0)
            })?
            .collect::<rusqlite::Result<HashSet<_>>>()?;
        let grant = self.agent_recheck(ctx)?;
        let approval = &grant["approval"];
        let automatic = &grant["automatic"];
        let auth = &ctx["authorization"];
        let hash = digest(&json!({"toolName":"messages_reply","arguments":args}));
        let exception = latest_exception(approval, self.now())
            && approval["toolName"] == "messages_reply"
            && approval["digest"] == hash;
        let disclosure = |id: &str| exception || contains(&p["disclosureDocumentIds"], id);
        if read
            .iter()
            .any(|id| !contains(sources, id) || !disclosure(id))
        {
            return fail(
                "permission",
                "任务已读取的资料尚未获准向此会话披露，请本人调整披露范围。",
            );
        }
        if items(sources).iter().any(|id| {
            let id = s(id);
            let source = s(&p["documentSources"][id]);
            !read.contains(id)
                || !disclosure(id)
                || !valid_document_source(id, source)
                || !text.contains(source)
        }) {
            return fail("permission", "回复必须引用实际读取且获准披露的准确来源。");
        }
        if auth["delegationType"] == "automatic_follow_up"
            && automatic["kind"] == "follow_up"
            && approval.is_null()
            && stable_id(&automatic["id"])
            && automatic["id"] == auth["replyRuleId"]
            && n(&automatic["expiresAtMs"]) > self.now()
            && task["autoRuleId"] == automatic["id"]
            && s(&task["businessKey"]).starts_with("delegate:")
            && task["delegation"]["stage"] == "sending"
            && task["delegationDelivery"]["kind"] == "follow"
            && automatic["binding"] == auth["followUpBinding"]
            && automatic["ownerOperationId"] == auth["ownerOperationId"]
            && auth["policyId"] == p["policyId"]
            && auth["policyVersion"] == p["version"]
            && auth["parametersSha256"] == hash
            && task["cloudGeneration"].is_null()
            && read.is_empty()
            && items(sources).is_empty()
        {
            return Ok(());
        }
        if auth["delegationType"] == "automatic_reply"
            && task["cloudGeneration"].is_null()
            && !s(&automatic["id"]).is_empty()
            && automatic["id"] == auth["replyRuleId"]
            && n(&automatic["expiresAtMs"]) > self.now()
            && task["autoRuleId"] == automatic["id"]
            && s(&task["businessKey"]).starts_with("inbox:")
            && task["trigger"] == "message"
            && !s(&args["parentMessageId"]).is_empty()
            && items(&task["source"]["messageIds"]).last() == Some(&args["parentMessageId"])
            && auth["policyId"] == p["policyId"]
            && auth["policyVersion"] == p["version"]
            && auth["parametersSha256"] == hash
            && items(sources).is_empty()
        {
            return Ok(());
        }
        if !exception
            || auth["delegationType"] != "owner_exception"
            || approval["approvalId"] != auth["approvalId"]
            || approval["taskId"] != task["taskId"]
            || approval["chatId"] != args["chatId"]
            || approval["policyId"] != p["policyId"]
            || approval["policyVersion"] != p["version"]
        {
            return fail("permission", "消息须由本人逐条确认。");
        }
        Ok(())
    }
}
