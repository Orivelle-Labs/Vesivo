//! Resettable statistics for Settings. The storage counts used for retention,
//! history invalidation and unresolved-send warnings always stay live.
use super::*;
use chrono::Datelike;

fn month_start(now: i64) -> Result<i64> {
    let first = Local
        .timestamp_millis_opt(now)
        .single()
        .and_then(|t| t.date_naive().with_day(1))
        .ok_or_else(|| safe_error("storage"))?;
    midnight(first)
}

// The takeover trial and live migration may be months apart. Anchor the
// imported bucket to the last retained addition, not the startup date.
// Older buckets already read as zero and roll over on the next addition.
fn import_month(db: &Connection, key: &str, now: i64) -> Result<i64> {
    let last: Option<i64> = db.query_row(
        "SELECT max(at) FROM (
           SELECT max(CAST(first_seen_ms AS INTEGER)) AS at FROM messages WHERE account_key=?1
           UNION ALL
           SELECT max(CAST(json_extract(message_json,'$.createTimeMs') AS INTEGER))
             FROM message_quotes WHERE account_key=?1)",
        [key],
        |r| r.get(0),
    )?;
    // An empty store has no additions. A skewed device clock or an invalid
    // future quote must not move the bucket beyond the current month.
    match last {
        None => Ok(0),
        Some(at) => month_start(at.max(0).min(now)),
    }
}

pub(in crate::inbox) fn has_body(v: &V) -> bool {
    v["text"].is_string()
        || v["richText"].is_string()
        || !items(&v["imageKeys"]).is_empty()
        || !items(&v["cloudLinks"]).is_empty()
}

// Legacy quote rows have no local receipt date. Use the original date only
// for their one-time import. Subsequent saves are dated by the local clock.
fn retained(db: &Connection, key: &str, since: Option<i64>) -> Result<(i64, i64)> {
    Ok(db.query_row(
        "SELECT count(*),
            (SELECT count(*) FROM message_quotes WHERE account_key=?1
              AND (?2 IS NULL OR json_extract(message_json,'$.createTimeMs')>=?2)
              AND (json_type(message_json,'$.text')='text' OR json_type(message_json,'$.richText')='text'))
            + count(*) FILTER(WHERE json_type(message_json,'$.text')='text'
                OR json_type(message_json,'$.richText')='text'
                OR json_array_length(message_json,'$.imageKeys')>0
                OR json_array_length(message_json,'$.cloudLinks')>0)
          FROM messages WHERE account_key=?1 AND (?2 IS NULL OR first_seen_ms>=?2)",
        params![key, since],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?)
}

fn display_counts(messages: i64, bodies: i64, operations: i64, unknown: i64) -> V {
    // JSON numbers cross a JavaScript boundary. Decimal strings keep the
    // exact tooltip value when a lifetime counter exceeds the safe range.
    let exact = |v: i64| {
        if v > 9_007_199_254_740_991 {
            json!(v.to_string())
        } else {
            json!(v)
        }
    };
    json!({"messageCount":exact(messages),"bodyCount":exact(bodies),
           "operationCount":exact(operations),"unknownCount":exact(unknown)})
}

impl Store {
    pub(in crate::inbox) fn init_counters(
        db: &Connection,
        key: &str,
        now: i64,
        import: bool,
    ) -> Result<()> {
        if db.exists("SELECT 1 FROM data_counters WHERE account_key<>?", [key])? {
            return Err(store::invalid_store());
        }
        if db.exists("SELECT 1 FROM data_counters WHERE account_key=?", [key])? {
            return Ok(());
        }
        let month = if import {
            import_month(db, key, now)?
        } else {
            month_start(now)?
        };
        let (messages, bodies) = retained(db, key, None)?;
        let (new_messages, new_bodies) = retained(db, key, Some(month))?;
        db.execute(
            "INSERT INTO data_counters
             (account_key,prior_operations,messages,bodies,month_ms,month_messages,month_bodies)
             VALUES (?,0,?,?,?,?,?)",
            params![key, messages, bodies, month, new_messages, new_bodies],
        )?;
        Ok(())
    }

    // Called in the same transaction as the first successful insert. Expiry,
    // recalls and deleting retained bodies must not subtract from additions.
    pub(in crate::inbox) fn count_additions(
        &self,
        now: i64,
        messages: i64,
        bodies: i64,
    ) -> Result<()> {
        if messages == 0 && bodies == 0 {
            return Ok(());
        }
        let changed = self.db.execute(
            "UPDATE data_counters SET messages=messages+?1, bodies=bodies+?2,
                month_messages=CASE WHEN month_ms=?3 THEN month_messages ELSE 0 END+?1,
                month_bodies=CASE WHEN month_ms=?3 THEN month_bodies ELSE 0 END+?2,
                month_ms=?3 WHERE account_key=?4",
            params![messages, bodies, month_start(now)?, self.key],
        )?;
        if changed != 1 {
            return Err(store::invalid_store());
        }
        Ok(())
    }

    pub(super) fn data_metrics(&self, now: i64) -> Result<V> {
        let month = month_start(now)?;
        let (reset, prior, messages, bodies, new_messages, new_bodies) = self.db.query_row(
            "SELECT reset_at_ms,prior_operations,messages,bodies,
                CASE WHEN month_ms=?1 THEN month_messages ELSE 0 END,
                CASE WHEN month_ms=?1 THEN month_bodies ELSE 0 END
             FROM data_counters WHERE account_key=?2",
            params![month, self.key],
            |r| {
                Ok((
                    r.get::<_, Option<i64>>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            },
        )?;
        let (kept, saved) = retained(&self.db, &self.key, None)?;
        // Send receipts are append-only, including through body erasure.
        // Skip the existing prefix rather than comparing timestamps: sends
        // immediately before and after a reset may share a millisecond.
        let (all_ops, all_unknown, ops, unknown, new_ops, new_unknown) = self.db.query_row(
            "SELECT count(*), count(*) FILTER(WHERE pending),
                count(*) FILTER(WHERE counted), count(*) FILTER(WHERE counted AND pending),
                count(*) FILTER(WHERE counted AND created_at_ms>=?3),
                count(*) FILTER(WHERE counted AND created_at_ms>=?3 AND pending)
             FROM (SELECT created_at_ms, status IN ('sending','accepted','unknown') AS pending,
                    row_number() OVER (ORDER BY rowid)>?2 AS counted
                FROM operations WHERE account_key=?1)",
            params![self.key, prior, month],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            },
        )?;
        let mut data = json!({"messageCount":kept,"bodyCount":saved,
            "operationCount":all_ops,"unknownCount":all_unknown});
        let mut stats = json!({
            "total":display_counts(messages,bodies,ops,unknown),
            "period":display_counts(new_messages,new_bodies,new_ops,new_unknown),
            "periodStartMs":reset.map_or(month,|at| at.max(month)),
        });
        if let Some(at) = reset {
            stats["resetAtMs"] = json!(at);
        }
        data["counts"] = stats;
        Ok(data)
    }
}

impl Service {
    pub(in crate::inbox) fn reset_data_counts(&self) -> Result<()> {
        if self.binding()?.is_null() {
            return fail("auth", "请先选择当前账号。");
        }
        let store = self.current_store()?;
        let now = self.now();
        let changed = store.db.execute(
            "UPDATE data_counters SET reset_at_ms=?1, month_ms=?2,
                messages=0,bodies=0,month_messages=0,month_bodies=0,
                prior_operations=(SELECT count(*) FROM operations WHERE account_key=?3)
             WHERE account_key=?3",
            params![now, month_start(now)?, store.key],
        )?;
        if changed != 1 {
            return Err(store::invalid_store());
        }
        self.changed()
    }
}
