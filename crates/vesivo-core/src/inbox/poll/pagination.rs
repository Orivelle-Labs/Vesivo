use super::*;

const MAX_BUFFERED: usize = 32 * 1024 * 1024;

// Page tokens belong to one exact query. Keep unfinished responses private
// to this monitor, never in a snapshot, a run receipt or the message store.
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Pages {
    pub(super) started_ms: i64,
    pub(super) requests: i64,
    pub(super) retries: i64,
    pub(super) duplicates: i64,
    pub(super) by_id: HashMap<String, V>,
    pub(super) token: V,
    pub(super) seen_tokens: HashSet<String>,
    pub(super) threads: threads::Scan,
}

pub(in crate::inbox) struct Pending {
    pub(in crate::inbox) chat: String,
    account: String,
    grant: String,
    checkpoint: i64,
    start: i64,
    end: i64,
    encoded: Option<Box<[u8]>>,
}

impl Pages {
    // Limit the combined payload of unfinished reads. Under memory pressure
    // start a shorter query instead of keeping bodies or advancing on a
    // partial response. A newer grant can start after the stored checkpoint.
    fn stage(&self, available: usize, floor: i64, end: i64) -> Result<(i64, Option<Box<[u8]>>)> {
        let encoded = serde_json::to_vec(self)?;
        if encoded.len() <= available {
            Ok((end, Some(encoded.into_boxed_slice())))
        } else if end > floor + 1 {
            Ok((floor + (end - floor) / 2, None))
        } else {
            Err(safe_error("unsupported"))
        }
    }
}

impl Window<'_> {
    pub(super) fn begin_pages(
        &self,
        service: &mut Service,
        start: i64,
        mut end: i64,
        checkpoint: i64,
    ) -> Result<(i64, Pages)> {
        // Take before fetching. Failed, cancelled or malformed continuations
        // must restart from the last committed checkpoint, not a stale token.
        let queue = &mut service.inbox.monitor.pending;
        if continuous_inbox(&self.grant)
            && let Some(index) = queue.iter().position(|p| p.chat == self.chat)
            && let Some(p) = queue.remove(index)
            && p.account == self.account
            && p.grant == self.grant_id()
            && p.checkpoint == checkpoint
            && p.start == start
            && p.end <= end
        {
            if let Some(encoded) = p.encoded {
                return Ok((p.end, serde_json::from_slice(&encoded)?));
            }
            end = p.end;
        }
        Ok((
            end,
            Pages {
                started_ms: service.now(),
                ..Default::default()
            },
        ))
    }

    pub(super) fn defer_pages(
        &self,
        service: &mut Service,
        mut pages: Pages,
        start: i64,
        end: i64,
        checkpoint: i64,
    ) -> Result<()> {
        pages.requests += self.requests;
        let buffered: usize = service
            .inbox
            .monitor
            .pending
            .iter()
            .filter_map(|p| p.encoded.as_ref())
            .map(|bytes| bytes.len())
            .sum();
        let (end, encoded) = pages.stage(
            MAX_BUFFERED.saturating_sub(buffered),
            start.max(checkpoint),
            end,
        )?;
        self.allowed(service)?;
        service.db.execute(
            "UPDATE runs SET status='partial',completed_ms=? WHERE run_id=?",
            params![service.now(), self.id],
        )?;
        service.inbox.monitor.pending.push_back(Pending {
            chat: self.chat.to_owned(),
            account: self.account.clone(),
            grant: self.grant_id().to_owned(),
            checkpoint,
            start,
            end,
            encoded,
        });
        Ok(())
    }
}

#[test]
fn staging_pressure_shortens_the_query_without_reusing_an_incompatible_token() {
    let pages = Pages {
        token: json!("old-range"),
        ..Default::default()
    };
    let size = serde_json::to_vec(&pages).unwrap().len();
    let (end, data) = pages.stage(size, 10, 20).unwrap();
    assert_eq!(end, 20);
    assert_eq!(
        serde_json::from_slice::<Pages>(&data.unwrap())
            .unwrap()
            .token,
        "old-range"
    );
    assert_eq!(pages.stage(size - 1, 10, 20).unwrap(), (15, None));
    assert_eq!(pages.stage(0, 10, 11).unwrap_err().kind, "unsupported");
}
