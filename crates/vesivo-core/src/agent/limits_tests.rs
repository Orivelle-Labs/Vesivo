//! Exercise the coordinator with its real queue and ledger, using only
//! synthetic memory reads. No test sleeps or calls a provider.
use super::*;

fn searches(round: usize, count: usize) -> V {
    let calls: Vec<_> = (0..count)
        .map(|i| {
            json!({"id":format!("read_{round}_{i}"), "name":"memory_search",
                         "arguments":{"query":"report"}})
        })
        .collect();
    json!({"role":"assistant","content":null,"toolCalls":calls})
}

fn queue_work(v: &mut Service) {
    let p = policy(v);
    call(v, "agent.policy.save", p);
    call(v, "tasks.create", owner_task());
}

#[test]
fn loop_limits_preserve_the_last_plan_and_never_dispatch_an_extra_call() {
    // A plan is executed at the beginning of the *next* round. The last
    // allowed inference can still leave an unexecuted plan for review.
    for (per_round, expected_rounds, executed, pending) in
        [(1, 8, 7, 1), (4, 5, 16, 4), (3, 6, 16, 2), (5, 1, 0, 0)]
    {
        let (_root, h, mut v) = setup();
        queue_work(&mut v);
        for i in 0..expected_rounds {
            h.push(searches(i, per_round));
        }
        v.agent_tick().unwrap();
        let t = v.agent_task(s(&first(&v)["taskId"])).unwrap();
        assert_eq!(h.count(), expected_rounds, "{t}");
        assert_eq!(t["status"], "waiting_owner");
        assert_eq!(t["usage"]["toolCalls"], executed);
        assert_eq!(items(&t["pendingCalls"]).len(), pending);
        assert_eq!(h.writes(), 0);
        if per_round == 3 {
            assert_eq!(t["pendingCalls"][0]["id"], "read_5_1");
        }
    }
}

#[test]
fn task_deadline_caps_each_call_and_rejects_the_last_subsecond() {
    for (elapsed, second) in [
        (59_999, Some(60_000)),
        (119_000, Some(1_000)),
        (119_001, None),
        (120_000, None),
    ] {
        let (_root, h, mut v) = setup();
        queue_work(&mut v);
        let clock = h.clone();
        *h.before_model_return.lock().unwrap() = Some(Box::new(move || clock.advance(elapsed)));
        h.push(searches(0, 1));
        h.push(answer("等待回复"));
        v.agent_tick().unwrap();
        let requests = h.requests.lock().unwrap();
        assert_eq!(requests[0]["timeoutMs"], 60_000);
        assert_eq!(requests.len(), 1 + usize::from(second.is_some()));
        assert_eq!(requests.get(1).map(|r| n(&r["timeoutMs"])), second);
        assert!(v.agent.deadline.is_none());
        if elapsed == 120_000 {
            let task = first(&v);
            assert_eq!(task["reason"], "本轮执行超时，进度已保留。");
            assert_eq!(task["usage"]["toolCalls"], 0);
        }
        assert_eq!(h.writes(), 0);
    }
}

#[test]
fn ordinary_input_counts_utf8_json_escaping_and_the_offered_tools() {
    let offered = tools(Some("memory_search"));
    let mut messages = json!([{"role":"user","content":"中\n\""}]);
    let overhead = json!({"messages":messages,"tools":offered})
        .to_string()
        .len();
    let content = messages[0]["content"].as_str().unwrap();
    messages[0]["content"] = json!(format!("{content}{}", "x".repeat(24_000 - overhead)));
    assert!(input_fits(&messages, &offered, MODEL_BYTES));
    messages[0]["content"] = json!(format!("{}x", s(&messages[0]["content"])));
    assert!(!input_fits(&messages, &offered, MODEL_BYTES));
    assert!(input_fits(&messages, &[], MODEL_BYTES));
    assert!(input_fits(&messages, &offered, REPLY_REVIEW_BYTES));
}
