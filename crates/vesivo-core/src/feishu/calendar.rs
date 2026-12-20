//! Each notification and event is a separate effect. Executing is written
//! before dispatch. After a crash either may be unknown, never prepared again.
use super::*;
const CALENDAR: &[&str] = &[
    "calendar:calendar:read",
    "calendar:calendar:readonly",
    "calendar:calendar",
];
const FREE_BUSY: &[&str] = &[
    "calendar:calendar.free_busy:read",
    "calendar:calendar:readonly",
    "calendar:calendar",
];
const EVENTS: &[&str] = &[
    "calendar:calendar.event:read",
    "calendar:calendar:readonly",
    "calendar:calendar",
];

struct Receipt {
    account: String,
    id: String,
    params: String,
    hash: String,
    key: String,
    event: Option<String>,
    event_status: String,
    invite_status: String,
}
impl Receipt {
    fn unknown(&self) -> V {
        json!({"ok":false,"kind":"unknown","status":"unknown","data":{"operationId":self.id,"eventId":self.event}})
    }
    fn update(
        &mut self,
        service: &Service,
        invite: bool,
        status: &str,
        event: Option<&str>,
    ) -> Result<()> {
        let sql = if invite {
            "UPDATE agent_calendar_operations SET invite_status=?1,updated_ms=?2 WHERE account_key=?3 AND operation_id=?4 AND invite_status=?5"
        } else {
            "UPDATE agent_calendar_operations SET event_status=?1,updated_ms=?2,event_id=COALESCE(?6,event_id) WHERE account_key=?3 AND operation_id=?4 AND event_status=?5"
        };
        let count = if invite {
            service.db.execute(
                sql,
                params![
                    status,
                    service.now(),
                    self.account,
                    self.id,
                    self.invite_status
                ],
            )?
        } else {
            service.db.execute(
                sql,
                params![
                    status,
                    service.now(),
                    self.account,
                    self.id,
                    self.event_status,
                    event
                ],
            )?
        };
        if count != 1 {
            return Err(safe_error("conflict"));
        }
        if invite {
            self.invite_status = status.to_owned();
        } else {
            self.event_status = status.to_owned();
            if let Some(id) = event {
                self.event = Some(id.to_owned());
            }
        }
        Ok(())
    }
}
fn timestamp(value: &V) -> Result<i64> {
    let raw = s(value);
    let mut normalized = raw.to_owned();
    if raw
        .as_bytes()
        .get(16)
        .is_some_and(|b| matches!(*b, b'Z' | b'+' | b'-'))
    {
        normalized.insert_str(16, ":00");
    }
    chrono::DateTime::parse_from_rfc3339(&normalized)
        .map(|d| d.timestamp_millis())
        .map_err(|_| safe_error("validation"))
}
fn status(r: &V) -> &'static str {
    if r["ok"] == true {
        "accepted"
    } else if yes(&r["resultUnknown"]) {
        "unknown"
    } else {
        "rejected"
    }
}
fn business_hash(args: &V, chat: &V) -> String {
    let mut data = args.clone();
    data["chatId"] = chat.clone();
    if let Some(ids) = data["attendeeIds"].as_array_mut() {
        ids.sort_by(|x, y| s(x).cmp(s(y)));
    }
    digest(&data)
}
fn not_dispatched(mut r: V) -> V {
    r["notDispatched"] = json!(true);
    r
}
impl Service {
    fn calendar_record(
        &self,
        account: &str,
        id: &str,
        business: Option<&str>,
    ) -> Result<Option<Receipt>> {
        Ok(self.db.query_row("SELECT operation_id,params_json,params_sha,idempotency_key,event_id,event_status,invite_status
            FROM agent_calendar_operations WHERE account_key=?1 AND (operation_id=?2 OR business_key=?3) ORDER BY operation_id=?2 DESC LIMIT 1",
            params![account,id,business],|r|Ok(Receipt{account:account.to_owned(),id:r.get(0)?,params:r.get(1)?,hash:r.get(2)?,key:r.get(3)?,event:r.get(4)?,event_status:r.get(5)?,invite_status:r.get(6)?})).optional()?)
    }
    fn calendar_read_check(&self, ctx: &V, binding: &V) -> Result<()> {
        self.check_tool(ctx, Some("calendar_read"), CALENDAR)?;
        self.check_tool(ctx, Some("calendar_read"), FREE_BUSY)?;
        if binding.is_null() || self.binding()? != *binding {
            return fail("permission", "本人连接绑定已变化，日历核对已停止。");
        }
        Ok(())
    }
    fn authorize_event(&self, args: &V, ctx: &V, inviting: bool) -> Result<()> {
        self.check_tool(
            ctx,
            Some("calendar_create"),
            &["calendar:calendar.event:create", "calendar:calendar"],
        )?;
        let policy = &ctx["policy"];
        if args["calendarId"] != policy["calendarId"]
            || !args["attendeeIds"].is_array()
            || items(&args["attendeeIds"])
                .iter()
                .any(|x| !contains(&policy["attendeeIds"], s(x)))
        {
            return fail("permission", "日历或参会人不在本人选定范围。");
        }
        if !items(&args["attendeeIds"]).is_empty() || inviting {
            self.check_tool(
                ctx,
                Some("calendar_invite"),
                &["calendar:calendar.event:update", "calendar:calendar"],
            )?;
        }
        Ok(())
    }
    fn availability(&self, args: &V, ctx: &V, creating: bool) -> Result<V> {
        if creating {
            self.authorize_event(args, ctx, false)?;
        } else {
            self.check_tool(ctx, Some("calendar_read"), FREE_BUSY)?;
        }
        if args["calendarId"] != ctx["policy"]["calendarId"] {
            return Ok(denied("permission"));
        }
        let owner = self.binding()?;
        self.check_tool(ctx, Some("calendar_read"), CALENDAR)?;
        let cal = self.cli("getCalendar", &json!({"calendarId":args["calendarId"]}))?;
        if creating {
            self.authorize_event(args, ctx, false)?;
            if cal["ok"] != true {
                return Ok(cal);
            }
        } else {
            self.calendar_read_check(ctx, &owner)?;
        }
        if cal["ok"] != true
            || cal["data"]["type"] != "primary"
            || cal["data"]["role"] != "owner"
            || cal["data"]["calendarId"] != args["calendarId"]
        {
            return Ok(denied("unsupported"));
        }
        self.calendar_read_check(ctx, &owner)?;
        let request = json!({"userId":owner["userOpenId"],"startTime":args["startTime"],"endTime":args["endTime"],"verifiedOwnerPrimary":true});
        let r = self.cli("freeBusy", &request)?;
        if creating {
            self.authorize_event(args, ctx, false)?;
        }
        self.calendar_read_check(ctx, &owner)?;
        if r["ok"] == true
            && (!r["data"]["busy"].is_array() || r["data"]["userId"] != owner["userOpenId"])
        {
            return Ok(denied("protocol"));
        }
        Ok(r)
    }
    pub(super) fn calendar_free_busy(&self, args: &V, ctx: &V) -> Result<V> {
        let r = self.availability(args, ctx, false)?;
        if r["ok"] != true {
            return Ok(r);
        }
        let data = merged(
            r["data"].clone(),
            &json!({"calendarId":args["calendarId"],"timeZone":args["timeZone"],"scope":"owner_primary_availability_only"}),
        );
        Ok(json!({"ok":true,"data":data}))
    }
    pub(super) fn calendar_create(&self, args: &V, ctx: &V) -> Result<V> {
        if !args.is_object() || !stable_id(&ctx["operationId"]) {
            return Ok(not_dispatched(denied("validation")));
        }
        let business = business_hash(args, &ctx["task"]["chatId"]);
        let account = s(&ctx["task"]["accountKey"]);
        let id = s(&ctx["operationId"]);
        let result = self.create_once(account, id, &business, args, ctx);
        if let Err(ref error) = result {
            if self
                .calendar_record(account, id, Some(&business))?
                .is_none_or(|r| r.event_status == "prepared")
            {
                return Ok(not_dispatched(denied(&error.kind)));
            }
        }
        result
    }
    fn create_once(&self, account: &str, id: &str, business: &str, args: &V, ctx: &V) -> Result<V> {
        self.authorize_event(args, ctx, false)?;
        let mut row = if let Some(old) = self.calendar_record(account, id, Some(business))? {
            if old.hash != digest(args) {
                return Ok(denied("conflict"));
            }
            if yes(&parse(&old.params)?["bodyDeleted"]) {
                return Ok(old.unknown());
            }
            old
        } else {
            self.db.execute("INSERT INTO agent_calendar_operations VALUES (?,?,?,?,?,?,NULL,'prepared','not_started',?,?)",
                params![account,id,business,args.to_string(),digest(args),self.id(),self.now(),self.now()])?;
            self.calendar_record(account, id, None)?
                .ok_or_else(|| safe_error("storage"))?
        };
        if row.event_status == "prepared" {
            let av = self.availability(args, ctx, true)?;
            if av["ok"] != true {
                return Ok(not_dispatched(av));
            }
            let (start, end) = (timestamp(&args["startTime"])?, timestamp(&args["endTime"])?);
            for busy in items(&av["data"]["busy"]) {
                if timestamp(&busy["startTime"])? < end && timestamp(&busy["endTime"])? > start {
                    return Ok(not_dispatched(denied("conflict")));
                }
            }
            self.authorize_event(args, ctx, false)?;
            row.update(self, false, "executing", None)?;
            let request = merged(args.clone(), &json!({"idempotencyKey":row.key}));
            let r = self
                .authorize_event(args, ctx, false)
                .and_then(|_| self.cli("createEvent", &request))
                .unwrap_or_else(|_| json!({"ok":false,"kind":"unknown","resultUnknown":true}));
            let event = r["data"]["eventId"].as_str().filter(|x| !x.is_empty());
            if r["ok"] == true && event.is_none() {
                row.update(self, false, "unknown", None)?;
                return Ok(row.unknown());
            }
            row.update(
                self,
                false,
                status(&r),
                if r["ok"] == true { event } else { None },
            )?;
            if r["ok"] != true {
                return Ok(
                    json!({"ok":false,"kind":kind(&r),"status":row.event_status,"data":{"operationId":row.id,"eventId":row.event}}),
                );
            }
        }
        if matches!(row.event_status.as_str(), "unknown" | "executing") || row.event.is_none() {
            return Ok(row.unknown());
        }
        if row.invite_status == "not_started" && !items(&args["attendeeIds"]).is_empty() {
            if self.readback_event(&row, args, ctx)?.is_none() {
                return Ok(row.unknown());
            }
            self.authorize_event(args, ctx, true)?;
            row.update(self, true, "executing", None)?;
            let p = json!({"calendarId":args["calendarId"],"eventId":row.event,"attendeeIds":args["attendeeIds"]});
            let r = self
                .authorize_event(args, ctx, true)
                .and_then(|_| self.cli("inviteAttendees", &p))
                .unwrap_or_else(|_| json!({"ok":false,"kind":"unknown","resultUnknown":true}));
            row.update(self, true, status(&r), None)?;
            if r["ok"] != true {
                return Ok(
                    json!({"ok":false,"kind":kind(&r),"status":if row.invite_status=="rejected"{"accepted"}else{"unknown"},"data":{"operationId":row.id,"eventId":row.event,"eventCreated":true,"invitesVerified":false}}),
                );
            }
        }
        self.verify_calendar(row, args, ctx)
    }
    fn readback_event(&self, row: &Receipt, args: &V, ctx: &V) -> Result<Option<V>> {
        self.check_tool(ctx, None, EVENTS)?;
        let r = self.cli(
            "getEvent",
            &json!({"calendarId":args["calendarId"],"eventId":row.event}),
        )?;
        self.check_tool(ctx, None, EVENTS)?;
        let event = &r["data"];
        let summary = if yes(&args["bodyDeleted"]) {
            sha256(event["summary"].to_string()) == args["summarySha256"]
        } else {
            event["summary"] == args["summary"]
        };
        if r["ok"] != true
            || !summary
            || event["eventId"].as_str() != row.event.as_deref()
            || event["calendarId"] != args["calendarId"]
            || event["startTimeSec"] != timestamp(&args["startTime"])?.div_euclid(1000)
            || event["endTimeSec"] != timestamp(&args["endTime"])?.div_euclid(1000)
            || event["timeZone"] != args["timeZone"]
            || event["endTimeZone"] != args["timeZone"]
        {
            return Ok(None);
        }
        Ok(Some(event.clone()))
    }
    fn verify_calendar(&self, mut row: Receipt, args: &V, ctx: &V) -> Result<V> {
        let Some(mut event) = self.readback_event(&row, args, ctx)? else {
            return Ok(row.unknown());
        };
        let mut members = Vec::new();
        let mut seen = HashSet::new();
        let mut request = json!({"calendarId":args["calendarId"],"eventId":row.event});
        for page in 0..5 {
            self.check_tool(ctx, None, EVENTS)?;
            let a = self.cli("listAttendees", &request)?;
            self.check_tool(ctx, None, EVENTS)?;
            let data = &a["data"];
            if a["ok"] != true || !data["attendees"].is_array() || !data["hasMore"].is_boolean() {
                return Ok(row.unknown());
            }
            members.extend_from_slice(items(&data["attendees"]));
            if data["hasMore"] == false {
                break;
            }
            let token = s(&data["nextPageToken"]);
            if page == 4 || token.is_empty() || !seen.insert(token.to_owned()) {
                return Ok(row.unknown());
            }
            request["pageToken"] = json!(token);
        }
        let owner = self.binding()?;
        let invited = &args["attendeeIds"];
        if members
            .iter()
            .any(|a| !contains(invited, s(&a["userId"])) && a["userId"] != owner["userOpenId"])
        {
            return Ok(row.unknown());
        }
        if items(invited)
            .iter()
            .any(|id| !members.iter().any(|a| a["userId"] == *id))
        {
            let mut unknown = row.unknown();
            if row.invite_status == "not_started" && !yes(&args["bodyDeleted"]) {
                unknown["resumeSafe"] = json!(true);
                unknown["notDispatchedInvite"] = json!(true);
            }
            return Ok(unknown);
        }
        self.atomic(|| {
            row.update(self, false, "verified", None)?;
            row.update(self, true, "verified", None)
        })?;
        if yes(&args["bodyDeleted"]) {
            remove(&mut event, "summary");
        }
        let data = merged(
            event,
            &json!({"operationId":row.id,"attendees":members,"level":"platform_readback","invitationsAcceptedByParticipants":false}),
        );
        Ok(
            json!({"ok":true,"kind":"success","status":"verified","data":data,"evidence":{"operationId":row.id,"eventId":row.event,"calendarId":args["calendarId"],"startTime":args["startTime"],"endTime":args["endTime"],"timeZone":args["timeZone"],"attendeeIds":invited,"level":"platform_readback"}}),
        )
    }
    pub(super) fn calendar_reconcile(&self, args: &V, ctx: &V) -> Result<V> {
        let id = args["operationId"]
            .as_str()
            .unwrap_or_else(|| s(&ctx["operationId"]));
        let Some(row) = self
            .calendar_record(s(&ctx["task"]["accountKey"]), id, None)?
            .filter(|r| r.event.is_some())
        else {
            return Ok(
                json!({"ok":false,"kind":"unknown","status":"unknown","data":{"operationId":id}}),
            );
        };
        let Ok(original) = parse(&row.params) else {
            return Ok(denied("unknown"));
        };
        if original["calendarId"] != ctx["policy"]["calendarId"] {
            return Ok(denied("permission"));
        }
        self.verify_calendar(row, &original, ctx)
    }
}
