use super::super::tests::scratch;
use super::*;
use crate::protocol::NativeError;
use std::{
    cell::{Cell, RefCell},
    sync::Arc,
};
use vesivo_core::Service;

struct Offline;
impl vesivo_core::Host for Offline {
    fn call(&self, kind: &str, _: Value) -> vesivo_core::Result<Value> {
        panic!("unexpected external operation: {kind}")
    }
    fn emit(&self, _: Value) {}
}

#[test]
fn preparation_errors_and_lost_replies_release_the_same_worker() {
    for paused in [false, true] {
        let dir = scratch();
        let worker = RefCell::new(Service::open(&dir, Arc::new(Offline)).unwrap());
        let revision = worker.borrow().revision().unwrap();
        let set = json!({"requestId":"pause","method":"runtime.pause","params":{"paused":paused},"expectedRevision":revision});
        assert_eq!(worker.borrow_mut().handle(&set, false)["ok"], true);
        for mode in ["timeout", "malformed", "stage_failure"] {
            let released = Cell::new(false);
            let hold = prepare(
                |r, _| {
                    let answer = worker.borrow_mut().handle(&json!(r), true);
                    if r.method == "runtime.cancelUpdate" {
                        assert_eq!(answer["data"]["released"], true);
                        released.set(true);
                    } else {
                        assert_eq!(answer["data"]["ready"], true);
                        match mode {
                            "timeout" => return Err(NativeError::new("unknown", "reply lost")),
                            "malformed" => return Ok(json!({"ok":true})),
                            _ => {}
                        }
                    }
                    Ok(answer)
                },
                WAIT,
            );
            assert_eq!(hold.is_ok(), mode == "stage_failure");
            if mode == "timeout" {
                assert_eq!(hold.as_ref().err().unwrap().message, ACTIVITY_TIMEOUT);
            }
            drop(hold);
            assert!(released.get());
            let revision = worker.borrow().revision().unwrap();
            let change = json!({"method":"preferences.save","requestId":mode,"expectedRevision":revision,
                "params":{"appearance":"dark","defaultMarker":true}});
            assert_eq!(worker.borrow_mut().handle(&change, false)["ok"], true);
            assert_eq!(
                worker.borrow().snapshot().unwrap()["runtime"]["paused"],
                paused
            );
        }
        drop(worker);
        fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn pending_batches_share_one_reservation_even_if_sleep_interrupts_the_wait() {
    for interrupted in [false, true] {
        let sent = RefCell::new(Vec::<ProductRequest>::new());
        let hold = prepare(
            |r, _| {
                let mut sent = sent.borrow_mut();
                sent.push(r);
                Ok(match sent.len() {
                    1 => json!({"ok":true,"data":{"ready":false}}),
                    2 if interrupted => json!({"ok":false,"error":{"message":UPDATE_SLEEP}}),
                    2 => json!({"ok":true,"data":{"ready":true}}),
                    _ => json!({"ok":true,"data":{"released":true}}),
                })
            },
            WAIT,
        );
        assert_eq!(
            hold.as_ref().err().map(|e| e.message),
            interrupted.then_some(UPDATE_SLEEP)
        );
        drop(hold);
        let sent = sent.into_inner();
        assert_eq!(sent.len(), 3);
        assert_eq!(sent[0].request_id, sent[1].request_id);
        assert_eq!(sent[2].method, "runtime.cancelUpdate");
        assert_eq!(sent[2].params["prepareId"], sent[0].request_id);
    }
}

#[test]
fn refusal_before_reservation_has_no_side_effects() {
    for message in [UPDATE_CONNECTION, UPDATE_SLEEP] {
        let failure = prepare(
            |r, _| {
                assert_eq!(r.method, "runtime.prepareUpdate");
                Ok(json!({"ok":false,"error":{"message":message}}))
            },
            WAIT,
        )
        .err()
        .unwrap();
        assert_eq!(failure.message, message);
    }
    assert_eq!(
        prepare(|_, _| unreachable!(), Duration::ZERO)
            .err()
            .unwrap()
            .message,
        ACTIVITY_TIMEOUT
    );
}

#[test]
fn confirmed_stop_relaunches_after_success_or_recoverable_activation_failure() {
    for success in [true, false] {
        let quit = QuitGate::default();
        let attempts = Cell::new(0);
        let restarted = Cell::new(false);
        let result = finish(
            &quit,
            Hold(Some(|| panic!("cannot reuse a stopped worker"))),
            || {
                attempts.set(attempts.get() + 1);
                if attempts.get() == 1 {
                    Err(error(UNCONFIRMED))
                } else {
                    Ok(())
                }
            },
            || {
                assert_eq!(attempts.get(), 2);
                if success {
                    Outcome::Installed
                } else {
                    Outcome::Recoverable(error(STORAGE))
                }
            },
            || {
                assert!(quit.confirmed());
                restarted.set(true);
            },
        );
        assert_eq!(
            result.err().map(|e| e.message),
            (!success).then_some(STORAGE)
        );
        assert!(restarted.get());
    }
}

#[test]
fn existing_quit_releases_reservation_and_unsafe_restart_is_never_attempted() {
    let quit = QuitGate::default();
    assert!(quit.begin());
    let released = Cell::new(false);
    let result = finish(
        &quit,
        Hold(Some(|| released.set(true))),
        || unreachable!(),
        || unreachable!(),
        || unreachable!(),
    );
    assert_eq!(result.unwrap_err().message, EXITING);
    assert!(released.get());
    for stopped in [false, true] {
        let quit = QuitGate::default();
        let result = finish(
            &quit,
            Hold(Some(|| unreachable!())),
            || if stopped { Ok(()) } else { Err(error(STORAGE)) },
            || {
                assert!(stopped);
                Outcome::Unverified
            },
            || unreachable!(),
        );
        assert_eq!(
            result.unwrap_err().message,
            if stopped { UNVERIFIED } else { UNCONFIRMED }
        );
        assert!(quit.exiting() && !quit.confirmed() && quit.begin());
    }
}

#[tokio::test]
async fn native_jobs_wait_only_until_idle_interruption_or_deadline() {
    let busy = Cell::new(true);
    wait_for_idle(Instant::now() + WAIT, || Ok(!busy.replace(false)))
        .await
        .unwrap();
    let timeout = wait_for_idle(Instant::now() + Duration::from_millis(5), || Ok(false)).await;
    assert_eq!(timeout.unwrap_err().message, MODEL_TIMEOUT);
    let exit = wait_for_idle(Instant::now() + WAIT, || Err(error(EXITING))).await;
    assert_eq!(exit.unwrap_err().message, EXITING);
}
