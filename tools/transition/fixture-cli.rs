// Synthetic subprocess for the migration exercise only. Never links into an app.
use std::{env, fs, io::Write, path::PathBuf, process::Command};
fn main() {
    let data = PathBuf::from(env::var_os("VESIVO_DATA_DIR").unwrap());
    assert!(data.ends_with("fixture-data"));
    let cli = data.join("external/v1/feishu");
    assert_eq!(env::current_dir().unwrap(), cli.join("cwd"));
    assert_eq!(
        PathBuf::from(env::var_os("HOME").unwrap()),
        cli.join("home")
    );
    assert_eq!(env::var("PATH").unwrap(), "/usr/bin:/bin");
    assert_eq!(env::var("LARKSUITE_CLI_NO_UPDATE_NOTIFIER").unwrap(), "1");
    for path in [
        "native.sqlite",
        "external/v1/codex/auth.json",
        "external/v1/node/private",
        "updates/private",
        "lark-config/private",
        "../host-canary",
    ] {
        let path = data.join(path);
        assert_eq!(
            fs::read(&path).unwrap_err().kind(),
            std::io::ErrorKind::PermissionDenied
        );
        assert_eq!(
            fs::OpenOptions::new()
                .write(true)
                .open(&path)
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::PermissionDenied
        );
    }
    assert_eq!(
        Command::new("/usr/bin/true").status().unwrap_err().kind(),
        std::io::ErrorKind::PermissionDenied
    );
    let args = env::args().skip(1).collect::<Vec<_>>();
    let mut log = fs::OpenOptions::new()
        .append(true)
        .open(cli.join("logs/operations"))
        .unwrap();
    let id = fs::read_to_string(cli.join("config/synthetic-owner")).unwrap();
    assert!(matches!(id.as_str(), "ou_fixture_owner" | "ou_changed"));
    if args == ["auth", "status", "--json"] {
        writeln!(log, "status").unwrap();
        let status = r#"{"appId":"cli_fixture","brand":"feishu","identities":{"user":{"available":true,"status":"ready","openId":"OWNER","scope":"im:chat:read im:message im:message.p2p_msg:get_as_user im:message.group_msg:get_as_user im:message.reactions:read offline_access","refreshExpiresAt":"2035-01-01T00:00:00Z","accessToken":"MUST_STAY_PRIVATE"}},"tokenType":"DPoP","dpopKeyStatus":"available","dpopKeyProvider":"software-file","dpopKeySecurityLevel":"L3"}"#;
        println!("{}", status.replace("OWNER", &id));
    } else if args
        == [
            "api",
            "GET",
            "/open-apis/authen/v1/user_info",
            "--as",
            "user",
            "--format",
            "json",
        ]
    {
        writeln!(log, "identity").unwrap();
        let info = r#"{"ok":true,"identity":"user","data":{"open_id":"OWNER","tenant_key":"tenant_fixture","name":"本地合成身份","email":"MUST_STAY_PRIVATE"}}"#;
        println!("{}", info.replace("OWNER", &id));
    } else {
        writeln!(log, "forbidden").unwrap();
        panic!("unapproved CLI action");
    }
}
