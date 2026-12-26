//! Private registration and login state. Only short-lived references and
//! the browser-facing authorization URL leave the service process.
use super::*;
use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn protocol() -> Error {
    transport_error("protocol")
}

fn state(root: &Path, slot: Option<Uuid>, name: &str) -> PathBuf {
    let owner = slot.map_or_else(|| "default".to_owned(), |id| id.to_string());
    feishu_directory(root, slot)
        .join("state")
        .join(format!("{owner}-{name}.bin"))
}

fn registration(root: &Path, slot: Option<Uuid>, request: &V) -> Result<PathBuf> {
    let id = canonical(s(&request["attemptId"]))?;
    Ok(state(root, slot, &format!("registration-{id}")))
}

fn secret(value: &str) -> bool {
    !value.is_empty() && value.encode_utf16().count() <= 4096 && !value.contains(['\r', '\n', '\0'])
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
enum Entry {
    Started {
        sent: bool,
        started: i64,
    },
    Awaiting {
        reference: Uuid,
        code: String,
        url: String,
        expires: i64,
        interval: i64,
    },
    Created {
        app: String,
        secret: String,
        created: i64,
    },
}

impl Drop for Entry {
    fn drop(&mut self) {
        match self {
            Self::Awaiting { code, .. } => code.zeroize(),
            Self::Created { secret, .. } => secret.zeroize(),
            _ => (),
        }
    }
}

impl Entry {
    fn public(&self) -> V {
        match self {
            Self::Started { started, .. } => json!({"stage":"begin_started","startedAtMs":started}),
            Self::Awaiting {
                reference,
                url,
                expires,
                interval,
                ..
            } => {
                json!({"stage":"awaiting_browser","deviceCode":reference,"url":url,"expiresAtMs":expires,"intervalSec":interval})
            }
            Self::Created { app, created, .. } => {
                json!({"stage":"created","appId":app,"createdAtMs":created,"storedByService":true})
            }
        }
    }

    fn begin(mut reply: V) -> Result<Self> {
        let V::String(code) = reply["device_code"].take() else {
            return Err(protocol());
        };
        let user = s(&reply["user_code"]);
        let ttl = reply["expire_in"]
            .as_i64()
            .or_else(|| reply["expires_in"].as_i64())
            .unwrap_or(600);
        if !(1..=8192).contains(&code.len())
            || code.chars().any(char::is_control)
            || !(1..=512).contains(&user.encode_utf16().count())
            || user.chars().any(char::is_control)
            || user.contains(&code)
            || !(1..=3600).contains(&ttl)
        {
            return Err(protocol());
        }
        let interval = reply["interval"]
            .as_i64()
            .filter(|n| *n > 0)
            .unwrap_or(5)
            .min(60);
        let mut url = url::Url::parse("https://open.feishu.cn/page/cli").map_err(|_| protocol())?;
        url.query_pairs_mut()
            .append_pair("user_code", user)
            .append_pair("lpv", "1.0.100")
            .append_pair("ocv", "1.0.100")
            .append_pair("from", "cli");
        Ok(Self::Awaiting {
            reference: Uuid::new_v4(),
            code,
            url: url.into(),
            expires: now() + ttl * 1000,
            interval,
        })
    }
}

pub(super) fn credential(
    root: &Path,
    ledger: &Ledger,
    request: &V,
    slot: Option<Uuid>,
) -> Result<V> {
    let op = s(&request["operation"]);
    if !only(request, &["operation", "slot", "attemptId", "value"])
        || (op != "set" && request.get("value").is_some())
    {
        return Err(invalid());
    }
    let path = registration(root, slot, request)?;
    let entry: Option<Entry> = vault::load(&path)?;
    match op {
        "get" => return Ok(entry.map_or(V::Null, |e| V::String(e.public().to_string()))),
        "delete" => {
            if let Some(record) = entry {
                let saved = matches!(&record,Entry::Created{app,..} if configured_app(root,slot)?.as_ref()==Some(app));
                if !saved && !ledger.disposable(slot) {
                    return Err(storage());
                }
                vault::delete(&path)?;
            }
        }
        "set" => {
            let raw = s(&request["value"]);
            if raw.len() > 16384 {
                return Err(invalid());
            }
            let public: V = serde_json::from_str(raw).map_err(|_| invalid())?;
            let record = match entry {
                None if public["stage"] == "begin_started" => Entry::Started {
                    sent: false,
                    started: public["startedAtMs"].as_i64().ok_or_else(invalid)?,
                },
                Some(mut record) => {
                    let Entry::Awaiting { interval, .. } = &mut record else {
                        return Err(invalid());
                    };
                    *interval = public["intervalSec"]
                        .as_i64()
                        .filter(|i| (1..=60).contains(i))
                        .ok_or_else(invalid)?;
                    record
                }
                None => return Err(invalid()),
            };
            if public != record.public() {
                return Err(invalid());
            }
            vault::save(&path, &record)?;
        }
        _ => return Err(invalid()),
    }
    Ok(V::Null)
}

pub(super) fn register(
    root: &Path,
    cli: &Path,
    request: &V,
    slot: Option<Uuid>,
    cancelled: &dyn Fn() -> bool,
) -> Result<V> {
    let path = registration(root, slot, request)?;
    let mut entry: Entry = vault::load(&path)?.ok_or_else(storage)?;
    let send = |p| super::super::call(root, cli, "registration", p, cancelled);
    match (s(&request["action"]), &mut entry) {
        ("begin", Entry::Started { sent, .. })
            if !*sent && only(request, &["action", "attemptId", "slot"]) =>
        {
            *sent = true;
            // If the process loses the reply, never create another registration.
            vault::save(&path, &entry)?;
            let reply = send(json!({"action":"begin"}))?;
            if !reply["error"].is_null() {
                return Err(transport_error(if reply["error"] == "access_denied" {
                    "permission"
                } else {
                    "auth"
                }));
            }
            let pending = Entry::begin(reply)?;
            vault::save(&path, &pending)?;
            Ok(pending.public())
        }
        (
            "poll",
            Entry::Awaiting {
                reference,
                code,
                expires,
                ..
            },
        ) if only(request, &["action", "attemptId", "slot", "device_code"]) => {
            if canonical(s(&request["device_code"]))? != *reference {
                return Err(invalid());
            }
            if now() >= *expires {
                return Ok(json!({"error":"expired_token"}));
            }
            let reply = send(json!({"action":"poll","device_code":code}))?;
            poll_result(reply, |receipt| vault::save(&path, receipt))
        }
        _ => Err(invalid()),
    }
}

fn poll_result(mut reply: V, save: impl FnOnce(&Entry) -> Result<()>) -> Result<V> {
    let brand = &reply["user_info"]["tenant_brand"];
    if !brand.is_null() && brand != "" && brand != "feishu" {
        return Err(transport_error("unsupported"));
    }
    match s(&reply["error"]) {
        e @ ("authorization_pending"
        | "slow_down"
        | "access_denied"
        | "expired_token"
        | "invalid_grant") => return Ok(json!({"error":e})),
        "" if reply["error"].is_null() || reply["error"] == "" => (),
        _ => return Err(transport_error("auth")),
    }
    if reply["client_id"].is_null() && reply["client_secret"].is_null() {
        return Ok(json!({"error":"authorization_pending"}));
    }
    if !valid_app(s(&reply["client_id"])) || !secret(s(&reply["client_secret"])) {
        return Err(protocol());
    }
    let V::String(secret) = reply["client_secret"].take() else {
        return Err(protocol());
    };
    let created = Entry::Created {
        app: s(&reply["client_id"]).to_owned(),
        secret,
        created: now(),
    };
    // Save the issued credentials even if the user cancelled in flight. Do
    // not run the CLI here: the coordinator must still check for same-app reuse.
    save(&created)?;
    Ok(json!({"client_id":reply["client_id"],"storedByService":true}))
}

fn profile_plan(app: &str, value: &str) -> Result<Plan> {
    if !valid_app(app) || !secret(value) {
        return Err(invalid());
    }
    let mut plan = Plan::simple(&[
        "profile",
        "add",
        "--name",
        "vesivo",
        "--app-id",
        app,
        "--app-secret-stdin",
        "--brand",
        "feishu",
        "--use",
    ]);
    plan.input.extend_from_slice(value.as_bytes());
    plan.input.push(b'\n');
    Ok(plan)
}

#[cfg(feature = "windows-acceptance")]
pub(super) fn fixture(root: &Path, attempt: Uuid, app: &str) -> Result<()> {
    let path = registration(root, None, &json!({"attemptId":attempt}))?;
    if vault::load::<Entry>(&path)?.is_some() {
        return Err(storage());
    }
    let result = poll_result(
        json!({"client_id":app,"client_secret":format!("vesivo-disposable-{}-example",Uuid::new_v4())}),
        |entry| vault::save(&path, entry),
    )?;
    if result != json!({"client_id":app,"storedByService":true}) {
        return Err(storage());
    }
    Ok(())
}

fn initialize(
    root: &Path,
    cli: &Path,
    ledger: &mut Ledger,
    params: &V,
    slot: Option<Uuid>,
    cancelled: &dyn Fn() -> bool,
) -> Result<V> {
    if !only(params, &["attemptId", "appId"]) {
        return Err(invalid());
    }
    let path = registration(root, slot, params)?;
    let receipt: Entry = vault::load(&path)?.ok_or_else(storage)?;
    let Entry::Created { app, secret, .. } = &receipt else {
        return Err(storage());
    };
    if params["appId"] != app.as_str() {
        return Err(invalid());
    }
    let plan = profile_plan(app, secret)?;
    let base = feishu_directory(root, slot);
    ledger.invoke(root, slot, Some(app), || {
        let out = run(environment(root, cli, &base), &plan, cancelled).map_err(|_| storage())?;
        check_cancel(cancelled)?;
        if out.exit != Some(0) || configured_app(root, slot)?.as_ref() != Some(app) {
            return Err(storage());
        }
        verify_app(root, cli, slot, app, cancelled)?;
        Ok(ok(json!({})))
    })
}

pub(super) fn verify_app(
    root: &Path,
    cli: &Path,
    slot: Option<Uuid>,
    app: &str,
    cancelled: &dyn Fn() -> bool,
) -> Result<()> {
    let out = output(
        environment(root, cli, &feishu_directory(root, slot)),
        &["auth", "status", "--json"],
        cancelled,
    )?;
    let auth: V = serde_json::from_slice(&out.stdout)?;
    if auth["appId"] != app
        || auth["identities"]["bot"]["status"] != "ready"
        || auth["identities"]["user"]["available"] == true
    {
        return Err(storage());
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Login {
    id: Uuid,
    code: String,
    expires: i64,
}
impl Drop for Login {
    fn drop(&mut self) {
        self.code.zeroize();
    }
}

fn retain_login(mut result: V, save: impl FnOnce(&Login) -> Result<()>) -> Result<V> {
    if result["type"] != "pending" {
        return Ok(result);
    }
    let V::String(code) = result["deviceCode"].take() else {
        return Err(protocol());
    };
    let ttl = result["expiresIn"]
        .as_i64()
        .filter(|x| (1..=3600).contains(x))
        .ok_or_else(protocol)?;
    let url = url::Url::parse(s(&result["url"])).map_err(|_| protocol())?;
    if code.is_empty()
        || code.len() >= 8192
        || code.starts_with(['-', '@'])
        || code.chars().any(char::is_control)
        || url.as_str().contains(&code)
        || url
            .query_pairs()
            .any(|(k, v)| k == "device_code" || k == "deviceCode" || v.contains(&code))
    {
        return Err(protocol());
    }
    let login = Login {
        id: Uuid::new_v4(),
        code,
        expires: now() + ttl * 1000,
    };
    save(&login)?;
    Ok(json!({"ok":true,"type":"pending","deviceCode":login.id,"url":url.as_str(),"expiresIn":ttl}))
}

pub(super) fn cli(
    root: &Path,
    cli: &Path,
    ledger: &mut Ledger,
    mut request: V,
    slot: Option<Uuid>,
    cancelled: &dyn Fn() -> bool,
) -> Result<V> {
    if !only(&request, &["name", "params", "slot"]) {
        return Err(invalid());
    }
    let name = s(&request["name"]).to_owned();
    if name == "configInit" {
        return initialize(root, cli, ledger, &request["params"], slot, cancelled);
    }
    let login = matches!(name.as_str(), "beginLogin" | "completeLogin");
    let path = state(root, slot, "login");
    #[cfg(feature = "windows-acceptance")]
    let mut executed = false;
    let result = ledger.invoke(root, slot, None, || {
        if login {
            let current: Option<Login> = vault::load(&path)?;
            if name == "completeLogin" {
                let Some(value) = current else {
                    return Err(invalid());
                };
                if !only(&request["params"], &["deviceCode"])
                    || canonical(s(&request["params"]["deviceCode"]))? != value.id
                    || now() >= value.expires
                {
                    return Err(invalid());
                }
                request["params"]["deviceCode"] = json!(value.code);
            }
            // A new login supersedes its predecessor. Completion is one-shot.
            vault::delete(&path)?;
        }
        #[cfg(feature = "windows-acceptance")]
        {
            executed = true;
        }
        let result = super::super::call(root, cli, "cli", request, cancelled)?;
        if login {
            retain_login(result, |value| vault::save(&path, value))
        } else {
            Ok(result)
        }
    });
    #[cfg(feature = "windows-acceptance")]
    if name == "requireDpop" {
        return result.map_err(|error| policy_diagnostics::failure(error, executed));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    const SYNTHETIC: &str = "SYNTHETIC_PRIVATE_VALUE";

    #[test]
    fn registration_public_receipts_never_contain_private_fields() {
        let pending = Entry::begin(
            json!({"device_code":SYNTHETIC,"user_code":"public-fixture","interval":1}),
        )
        .unwrap();
        assert!(canonical(s(&pending.public()["deviceCode"])).is_ok());
        assert!(!pending.public().to_string().contains(SYNTHETIC));
        let issued = json!({"client_id":"cli_1234","client_secret":SYNTHETIC,"extra":SYNTHETIC});
        assert!(poll_result(issued.clone(), |_| Err(storage())).is_err());
        let mut saved = false;
        let receipt = poll_result(issued, |entry| {
            saved = true;
            assert!(!entry.public().to_string().contains(SYNTHETIC));
            assert!(matches!(entry,Entry::Created{secret,..} if secret == SYNTHETIC));
            Ok(())
        })
        .unwrap();
        assert!(saved);
        assert_eq!(
            receipt,
            json!({"client_id":"cli_1234","storedByService":true})
        );
        let pending =
            poll_result(json!({"error":"slow_down","debug":SYNTHETIC}), |_| panic!()).unwrap();
        assert_eq!(pending, json!({"error":"slow_down"}));
    }

    #[test]
    fn login_replaces_the_device_code_and_drops_unrecognized_fields() {
        let mut response = json!({"ok":true,"type":"pending","deviceCode":SYNTHETIC,"extra":SYNTHETIC,
            "url":"https://accounts.feishu.cn/oauth/v1/authorize?user_code=fixture","expiresIn":60});
        let mut reference = None;
        let visible = retain_login(response.clone(), |record| {
            assert_eq!(record.code, SYNTHETIC);
            reference = Some(record.id);
            Ok(())
        })
        .unwrap();
        assert_eq!(visible["deviceCode"], json!(reference));
        assert!(!visible.to_string().contains(SYNTHETIC));
        response["url"] = json!(format!(
            "https://accounts.feishu.cn/oauth/v1/authorize?device_code={SYNTHETIC}"
        ));
        assert!(retain_login(response, |_| panic!()).is_err());
    }

    #[test]
    fn initialization_is_stdin_only_and_recovery_is_slot_bound() {
        let plan = profile_plan("cli_1234", SYNTHETIC).unwrap();
        assert_eq!(plan.input.as_slice(), format!("{SYNTHETIC}\n").as_bytes());
        assert!(!plan.args.join(" ").contains(SYNTHETIC));
        assert_eq!(&plan.args[..4], ["profile", "add", "--name", "vesivo"]);
        assert!(profile_plan("cli_../", "fixture").is_err());
        assert!(profile_plan("cli_1234", "fixture\nsecond").is_err());
        let attempt = json!({"attemptId":Uuid::new_v4()});
        let root = Path::new("synthetic");
        let a = registration(root, None, &attempt).unwrap();
        let b = registration(root, Some(Uuid::new_v4()), &attempt).unwrap();
        assert_ne!(a.file_name(), b.file_name());
        assert!(registration(root, None, &json!({"attemptId":"../"})).is_err());
    }
}
