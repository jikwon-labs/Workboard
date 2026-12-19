// What a new workspace holds when it goes up to an empty server: the
// iPhone app builds the same one (ios/WorkboardKit NewWorkspace.swift), and
// its tests read the golden this test writes.

use super::*;

/// Data::blank for an owner, and the people invite_people adds to it, as
/// JSON. The time #general was last read is left out (it is "now").
#[test]
fn new_workspace_matches_the_golden() {
    use serde_json::{json, Value};
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src/app/tests/new_workspace_golden.json");
    let owner = Member {
        id: 1,
        name: "Sam Lee".into(),
        color: [0x5f, 0x55, 0xee],
        email: "sam@example.com".into(),
        role: MemberRole::Owner,
        ..Default::default()
    };
    let without_time = |d: &Data| {
        let mut v = serde_json::to_value(d).unwrap();
        for c in v["channels"].as_array_mut().unwrap() {
            c["last_read"] = json!(0);
        }
        v
    };
    let blank = Data::blank("Acme Inc.", owner);
    let mut a = App::build(None, Some(blank.clone()));
    let emails: Vec<String> = [
        "dana.cho@example.com",
        "not an email",
        "SAM@example.com",
        "lee_min-ho@example.co.kr",
        "dana.cho@example.com",
        "ok@nodot",
        "  kim@example.org  ",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let added = a.invite_people(&emails, "Admin");
    let general = a
        .data
        .channels
        .iter()
        .find(|c| c.name == "general")
        .unwrap();
    let got = json!({
        "blank": without_time(&blank),
        "invite": {
            "emails": emails,
            "role": "Admin",
            "added": added,
            "members": serde_json::to_value(&a.data.members).unwrap(),
            "general_members": general.members,
            "next_id": a.data.next_id,
        },
    });
    let text = serde_json::to_string_pretty(&got).unwrap() + "\n";
    if std::env::var_os("WB_GOLDEN_WRITE").is_some() || !path.exists() {
        std::fs::write(&path, &text).unwrap();
    }
    let want: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(
        serde_json::to_string_pretty(&got).unwrap(),
        serde_json::to_string_pretty(&want).unwrap(),
        "Data::blank or invite_people changed: run with WB_GOLDEN_WRITE=1 and check the iPhone's NewWorkspace.swift"
    );
}
