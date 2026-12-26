use super::*;

#[test]
fn desktop_cannot_access_account_even_with_a_well_formed_request() {
    for kind in ["profile", "credential", "registration", "cli"] {
        let error = dispatch(
            Path::new("synthetic"),
            Path::new("lark-cli.exe"),
            kind,
            json!({"operation":"clear"}),
            &|| false,
        )
        .unwrap_err();
        assert_eq!(error.kind, "permission");
    }
}

#[test]
fn paths_and_non_canonical_or_nil_slots_are_rejected() {
    for input in [
        "../config",
        "10000000-0000-4000-8000-00000000000A",
        "00000000-0000-0000-0000-000000000000",
    ] {
        assert!(selected(&json!({"slot":input})).is_err());
    }
    let id = Uuid::new_v4();
    assert_eq!(selected(&json!({"slot":id})).unwrap(), Some(id));
    assert!(!only(
        &json!({"operation":"clear","path":"synthetic"}),
        &["operation", "slot"]
    ));
}
