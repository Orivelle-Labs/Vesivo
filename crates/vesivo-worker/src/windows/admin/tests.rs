//! No accounts, SCM, elevation or real filesystem operations in unit tests.
use super::*;

const A: &str = "S-1-5-21-101-202-303-1001";
const B: &str = "S-1-5-21-101-202-303-1002";
const SA: &str = "S-1-5-80-11-22-33-44-55";
const SB: &str = "S-1-5-80-11-22-33-44-66";

#[test]
fn fixed_verbs_require_an_explicit_desktop_user_and_no_extra_parameters() {
    let parse = |args: &[&str]| arguments(args.iter().map(OsString::from));
    assert_eq!(parse(&["install", A]).unwrap().as_deref(), Some(A));
    assert_eq!(parse(&["uninstall"]).unwrap(), None);
    for args in [
        &[][..],
        &["install"],
        &["install", "S-1-5-18"],
        &["install", "S-1-5-32-544"],
        &["install", SA],
        &["install", "S-1-5-21-1-2-3-04"],
        &["install", A, B],
        &["install", A, "--path"],
        &["uninstall", A],
        &["start", A],
        &["repair", A],
    ] {
        assert!(parse(args).is_err());
    }
}

#[test]
fn setup_is_a_single_fixed_leaf_and_service_commands_are_quoted() {
    let id = "11223344556677889900aabbccddeeff";
    assert!(image::valid_stage_name(&format!("Vesivo.Setup-{id}")));
    for bad in [
        "Vesivo",
        "Vesivo.Setup-",
        "Vesivo.Setup-..",
        "Vesivo.Setup-11223344556677889900AABBCCDDEEFF",
        "Vesivo.Setup-11223344556677889900aabbccddeeffx",
        "Vesivo.Setup-11223344556677889900aabbccddeeff\\subfolder",
    ] {
        assert!(!image::valid_stage_name(bad));
    }
    let account = Identity::new(A.into()).unwrap();
    let exe = r"C:\Program Files\Vesivo\resources\worker\vesivo-worker.exe";
    assert_eq!(
        account.command(Path::new(exe)).unwrap(),
        format!("\"{exe}\" --feishu-service {A}")
    );
    assert!(
        account
            .command(Path::new(r"C:\Program Files\Vesivo\other.exe"))
            .is_err()
    );
}

fn two_users() -> Inventory {
    let mut state = Inventory::empty();
    state.users = vec![
        User {
            owner: A.into(),
            sid: Some(SA.into()),
            active: true,
        },
        User {
            owner: B.into(),
            sid: Some(SB.into()),
            active: false,
        },
    ];
    state
}

#[test]
fn interrupted_registration_preserves_the_former_owner_without_reactivating_retired_accounts() {
    let mut state = two_users();
    assert!(state.wanted(&state.users[0]));
    assert!(!state.wanted(&state.users[1]));
    state.mode = Mode::Install {
        requested: Some(B.into()),
        creating: Some(B.into()),
    };
    state.validate().unwrap();
    let bytes = serde_json::to_vec(&state).unwrap();
    let mut recovered: Inventory = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(recovered, state);
    assert!(recovered.wanted(&recovered.users[0]));
    assert!(recovered.wanted(&recovered.users[1]));
    assert!(recovered.creating(B));
    recovered.mode = Mode::Idle;
    assert_eq!(recovered, two_users());
    recovered.mode = Mode::Uninstall;
    assert!(!recovered.creating(B));
    assert!(!recovered.wanted(&recovered.users[1]));
    assert_eq!(recovered.service_sids().len(), 2);
}

#[test]
fn a_damaged_installation_preserves_only_the_committed_owners_for_repair() {
    let mut state = two_users();
    state.mode = Mode::Repair;
    let bytes = serde_json::to_vec(&state).unwrap();
    let recovered: Inventory = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(state, recovered);
    recovered.validate().unwrap();
    assert!(recovered.wanted(&recovered.users[0]));
    assert!(!recovered.wanted(&recovered.users[1]));
    assert!(recovered.requested().is_none());
    assert!(!recovered.creating(A) && !recovered.creating(B));
}

#[test]
fn duplicate_identities_cross_channel_and_incomplete_journals_are_rejected() {
    let mut state = two_users();
    state.users[1].owner = A.into();
    assert!(state.validate().is_err());
    let mut state = two_users();
    state.users[1].sid = Some(SA.into());
    assert!(state.validate().is_err());
    state.users[1].sid = Some("S-1-5-80-11-22-33-44-066".into());
    assert!(state.validate().is_err());
    state.users[1].sid = None;
    assert!(state.validate().is_err());
    state.mode = Mode::Install {
        requested: Some(B.into()),
        creating: Some(B.into()),
    };
    assert!(state.validate().is_ok());
    state.users[0].sid = None;
    assert!(state.validate().is_err());
    let mut value = serde_json::to_value(two_users()).unwrap();
    value["channel"] = "other".into();
    assert!(
        serde_json::from_value::<Inventory>(value.clone())
            .unwrap()
            .validate()
            .is_err()
    );
    value["imagePath"] = "unrecognized".into();
    assert!(serde_json::from_value::<Inventory>(value).is_err());
}
