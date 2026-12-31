//! Drain background work without ever writing the user's pause preference.
use super::*;
use crate::QuitGate;
use install::Outcome;
use tokio::time::{Instant, sleep, timeout_at};
use vesivo_core::{UPDATE_CONNECTION, UPDATE_SLEEP};

// One budget for the UI, coordinator and native model. A running agent step
// can use up to 120 seconds. Do not give each layer another full timeout.
const WAIT: Duration = Duration::from_secs(125);
const ACTIVITY_TIMEOUT: &str = "等待当前操作结束超时，尚未安装更新。请稍后重试。";
const MODEL_TIMEOUT: &str = "模型任务或凭据读取尚未结束，请稍后重试安装。";
const LOGIN: &str = "请先完成或取消模型登录，再安装更新。";
const EXITING: &str = "Vesivo 正在退出，本次更新已取消。";
const UNCONFIRMED: &str = "本机运行组件尚未确认停止，未替换应用。请再次退出并重新打开 Vesivo。";
const UNVERIFIED: &str = "无法确认应用目录或签名，已停止自动重启。请退出并核对安装的 Vesivo。";

struct Hold<F: FnOnce()>(Option<F>);
impl<F: FnOnce()> Drop for Hold<F> {
    fn drop(&mut self) {
        if let Some(release) = self.0.take() {
            release();
        }
    }
}

fn request(method: &str, params: Value) -> ProductRequest {
    ProductRequest {
        request_id: format!("native-{}", uuid::Uuid::new_v4()),
        method: method.into(),
        params,
        expected_revision: None,
    }
}

fn prepare(
    call: impl Fn(ProductRequest, Duration) -> NativeResult<Value>,
    timeout: Duration,
) -> NativeResult<Hold<impl FnOnce()>> {
    if timeout.is_zero() {
        return Err(error(ACTIVITY_TIMEOUT));
    }
    let start = request("runtime.prepareUpdate", json!({}));
    let until = Instant::now() + timeout;
    let mut reserved = false;
    let mut release = true;
    let result = (|| loop {
        let remaining = until.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(error(ACTIVITY_TIMEOUT));
        }
        let reply = call(start.clone(), remaining).map_err(|e| {
            if e.kind == "unknown" {
                error(ACTIVITY_TIMEOUT)
            } else {
                e
            }
        })?;
        if reply["ok"] == false {
            // A later denial (for instance a sleep event) does not revoke
            // the reservation made by an earlier ready:false response.
            release = reserved;
            return Err(error(match reply["error"]["message"].as_str() {
                Some(UPDATE_CONNECTION) => UPDATE_CONNECTION,
                Some(UPDATE_SLEEP) => UPDATE_SLEEP,
                _ => "本机数据维护或上次操作尚未完成，请核对状态后再安装更新。",
            }));
        }
        if reply["ok"] != true || !reply["data"]["ready"].is_boolean() {
            return Err(error("未能确认本机已准备好安装更新，请稍后重试。"));
        }
        if reply["data"]["ready"] == true {
            return Ok(());
        }
        reserved = true;
        // Let the coordinator run its next 250ms tick between checks.
        std::thread::sleep(
            until
                .saturating_duration_since(Instant::now())
                .min(Duration::from_millis(300)),
        );
    })();
    // Both writes originate from the same operation, in this order. Even
    // when the reply times out the release follows the late prepare in FIFO.
    let hold = Hold(release.then_some(move || {
        let cancel = request(
            "runtime.cancelUpdate",
            json!({"prepareId":start.request_id}),
        );
        let _ = call(cancel, Duration::from_secs(2));
    }));
    result?;
    Ok(hold)
}

fn check_status(services: &Services, quit: &QuitGate) -> NativeResult<()> {
    if quit.exiting() {
        return Err(error(EXITING));
    }
    if services.sleeping.load(Ordering::SeqCst) {
        return Err(error(UPDATE_SLEEP));
    }
    if services.model.login.pending() {
        return Err(error(LOGIN));
    }
    if services
        .feishu_window
        .lock()
        .map_err(|_| error(UPDATE_CONNECTION))?
        .is_some()
    {
        return Err(error(UPDATE_CONNECTION));
    }
    Ok(())
}

async fn wait_for_idle(until: Instant, idle: impl Fn() -> NativeResult<bool>) -> NativeResult<()> {
    timeout_at(until, async {
        while !idle()? {
            sleep(Duration::from_millis(50)).await;
        }
        Ok(())
    })
    .await
    .map_err(|_| error(MODEL_TIMEOUT))?
}

// Once worker.stop() starts the process cannot be reused. A confirmed stop
// ends in a relaunch after a failed backup, exchange or sync if the installed
// bundle is still verifiable. The journal resolves the next startup.
fn finish(
    quit: &QuitGate,
    mut hold: Hold<impl FnOnce()>,
    stop: impl Fn() -> NativeResult<()>,
    activate: impl FnOnce() -> Outcome,
    restart: impl FnOnce(),
) -> NativeResult<()> {
    if !quit.begin() {
        return Err(error(EXITING));
    }
    hold.0 = None;
    // Retrying the existing stop only observes a previously signalled group.
    if stop().or_else(|_| stop()).is_err() {
        quit.finish(false);
        return Err(error(UNCONFIRMED));
    }
    let result = match activate() {
        Outcome::Installed => Ok(()),
        Outcome::Recoverable(e) => Err(e),
        Outcome::Unverified => {
            quit.finish(false);
            return Err(error(UNVERIFIED));
        }
    };
    quit.finish(true);
    restart();
    result
}

pub(super) async fn install(
    app: &tauri::AppHandle,
    services: &Services,
    request_id: &str,
    root: PathBuf,
    bytes: Vec<u8>,
    target: String,
) -> NativeResult<Value> {
    let state = app.state::<HostState>();
    let until = Instant::now() + WAIT;
    // A queued writer also prevents new try_read() calls from jumping ahead.
    let _activity = timeout_at(until, state.activity.write())
        .await
        .map_err(|_| error(ACTIVITY_TIMEOUT))?;
    check_status(services, &state.quit)?;
    let worker = services.worker.clone();
    let hold = tauri::async_runtime::spawn_blocking(move || {
        prepare(
            move |req, timeout| worker.call_with_timeout(req, timeout),
            until.saturating_duration_since(Instant::now()),
        )
    })
    .await
    .map_err(|_| error(ACTIVITY_TIMEOUT))??;
    wait_for_idle(until, || {
        check_status(services, &state.quit)?;
        Ok(services.worker.idle_for_update())
    })
    .await?;
    let _ = app.emit_to(
        "main",
        "vesivo://update-progress",
        json!({"requestId": request_id, "phase":"installing"}),
    );
    let version = target.clone();
    let staged = tauri::async_runtime::spawn_blocking(move || install::stage(root, bytes, &target))
        .await
        .map_err(|_| error(STORAGE))??;
    crate::takeover::registered(&services.data_dir, CURRENT)?;
    // An explicit quit must be able to stop the worker during a long drain
    // or extraction. The activity writer already excludes configuration IPC.
    let _gate = timeout_at(until, services.gate.lock())
        .await
        .map_err(|_| error(ACTIVITY_TIMEOUT))?;
    check_status(services, &state.quit)?;
    crate::lifecycle::close_all_isolated_auth(app)?;
    check_status(services, &state.quit)?;
    finish(
        &state.quit,
        hold,
        || services.worker.stop(),
        || staged.activate(&services.data_dir),
        || app.request_restart(),
    )?;
    Ok(view("verified", Some(&version)))
}

#[cfg(test)]
#[path = "update_handoff_tests.rs"]
mod tests;
