// SPDX-License-Identifier: CC0-1.0

//! `UnarchiveWave` end to end over HTTP: which waves it can unarchive, what unarchiving
//! WRITES, and which requests it refuses.
//!
//! THE RULE UNDER TEST: `UnarchiveWave` acts on one of the account's ARCHIVED waves and
//! records that one wave as no longer archived — the status is written on the stored record,
//! every other member of the record stays as it stood, and the answer is the record every
//! later reader reports, so the wave is listed as active again and is addressable by its id
//! (a further archive of it is served). A `waveID` that names none of the account's archived
//! waves — nothing at all, a wave another account holds, or one that is not archived,
//! including the wave this very operation has just restored — is the modelled
//! `ResourceNotFoundException` (404) with nothing written, the mirror of the rule
//! `ArchiveWave` resolves the wave it acts on by; and an account this service holds no
//! initialization of is told about the ACCOUNT ahead of the wave
//! (`UninitializedAccountException`, 400).
//!
//! The rows differ along what the rule generalises over: what the wave carries (name only, a
//! description, tags, the modelled maximum lengths, a single-character name), how many
//! applications it holds while archived (none, one, several), whether the request names the
//! served account explicitly, and how many archive/unarchive cycles the same wave goes
//! through. The recorded `UnarchiveWave(waveID=<one id>)` on a wave an `ArchiveWave` had just
//! archived is one row.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and the wave is read back through
//! this service's own `ListWaves`. The harness (`Mgn`) and the creation helpers are the ones
//! `application_lifecycle.rs` and `wave_application_membership.rs` define.

use serde_json::{json, Value};
use service_com_amazonaws_mgn_applicationmigrationservice::state::Wave;

use crate::application_lifecycle::{error_code, Mgn, EMULATOR_ACCOUNT, OTHER_ACCOUNT, REGION};
use crate::wave_application_membership::{associate, create_application};

/// The status the model states for `UnarchiveWave`
/// (`smithy_query(query="operation",operation="UnarchiveWave")`: `http.code` 200), which is
/// `ArchiveWave`'s too.
const UNARCHIVE_STATUS: u16 = 200;
const ARCHIVE_STATUS: u16 = 200;

/// `CreateWave`'s modelled success status.
const CREATE_STATUS: u16 = 201;

/// `ListWaves`' modelled success status.
const LIST_STATUS: u16 = 200;

/// The modelled refusal for an id the account holds no record of
/// (`ResourceNotFoundException`, `httpError` 404).
const NOT_FOUND: &str = "ResourceNotFoundException";
const NOT_FOUND_STATUS: u16 = 404;

/// The modelled refusal for an account this service is not initialized in
/// (`UninitializedAccountException`, `httpError` 400).
const UNINITIALIZED: &str = "UninitializedAccountException";
const UNINITIALIZED_STATUS: u16 = 400;

/// The `resourceType` a wave refusal names: the modelled resource shape
/// `com.amazonaws.mgn#WaveResource` without the `Resource` suffix.
const WAVE_RESOURCE_TYPE: &str = "Wave";

/// A `waveID` in the modelled shape (`^wave-[0-9a-zA-Z]{17}$`) that no wave holds.
const ABSENT_WAVE_ID: &str = "wave-YYYYYYYYYYYYYYYYY";

/// One unarchival case: the `CreateWave` body the record comes from, how many archived
/// applications the wave holds while it is archived, whether the unarchive call names the
/// served account, and how many archive/unarchive cycles the wave goes through.
struct Case {
    case: &'static str,
    create: Value,
    archived_applications: usize,
    names_the_account: bool,
    cycles: usize,
}

/// The class an unarchivable wave spans: what the wave carries, how many archived
/// applications it holds, whether the request names the served account, and how often the
/// same wave is archived and restored.
fn unarchival_cases() -> Vec<Case> {
    vec![
        Case {
            case: "name only, no applications",
            create: json!({"name": "cutover-wave"}),
            archived_applications: 0,
            names_the_account: false,
            cycles: 1,
        },
        Case {
            case: "name, description and tags",
            create: json!({
                "name": "wave two",
                "description": "the second wave",
                "tags": {"env": "dev", "team": "migration"},
            }),
            archived_applications: 0,
            names_the_account: false,
            cycles: 1,
        },
        Case {
            case: "a wave holding one archived application",
            create: json!({"name": "retired-wave", "description": "line one"}),
            archived_applications: 1,
            names_the_account: false,
            cycles: 1,
        },
        Case {
            case: "a wave holding three archived applications",
            create: json!({"name": "SAP ERP  prod (wave 1)"}),
            archived_applications: 3,
            names_the_account: false,
            cycles: 1,
        },
        Case {
            case: "the unarchive request names the served account",
            create: json!({"name": "explicit-account"}),
            archived_applications: 1,
            names_the_account: true,
            cycles: 1,
        },
        Case {
            // The modelled maxima: `name` @length 1..256, `description` @length 0..600
            // (`smithy_query(query="operation",operation="UnarchiveWave")`).
            case: "the modelled maximum name and description",
            create: json!({"name": "n".repeat(256), "description": "d".repeat(600)}),
            archived_applications: 0,
            names_the_account: false,
            cycles: 1,
        },
        Case {
            case: "a single-character name and an empty description",
            create: json!({"name": "w", "description": ""}),
            archived_applications: 0,
            names_the_account: false,
            cycles: 1,
        },
        Case {
            case: "three archive/unarchive cycles of one wave",
            create: json!({"name": "cycled-wave", "tags": {"tier": "billing"}}),
            archived_applications: 0,
            names_the_account: false,
            cycles: 3,
        },
    ]
}

/// `CreateWave` with `request`, answering the `waveID` of the created record.
async fn create_wave_from(mgn: &Mgn, case: &str, request: &Value) -> String {
    let (status, created) = mgn.call("CreateWave", request).await;
    assert_eq!(
        status, CREATE_STATUS,
        "case {case:?}: CreateWave expected {CREATE_STATUS}, got {status} with {created:?}"
    );
    created["waveID"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no waveID in {created:?}"))
        .to_string()
}

/// `ArchiveWave`, asserting the modelled success and an archived record.
async fn archive_wave(mgn: &Mgn, case: &str, request: &Value) -> Value {
    let (status, archived) = mgn.call("ArchiveWave", request).await;
    assert_eq!(
        (status, archived["isArchived"].as_bool()),
        (ARCHIVE_STATUS, Some(true)),
        "case {case:?}: ArchiveWave({request:?}) expected {ARCHIVE_STATUS} and an archived \
         record, got {status} with {archived:?}"
    );
    archived
}

/// `UnarchiveWave` for `request`, answering the status and the parsed body.
async fn unarchive_wave(mgn: &Mgn, request: &Value) -> (u16, Value) {
    mgn.call("UnarchiveWave", request).await
}

/// `ArchiveApplication`, asserting the modelled success.
async fn archive_application(mgn: &Mgn, case: &str, application_id: &str) {
    let (status, archived) = mgn
        .call(
            "ArchiveApplication",
            &json!({"applicationID": application_id}),
        )
        .await;
    assert_eq!(
        (status, archived["isArchived"].as_bool()),
        (200, Some(true)),
        "case {case:?}: ArchiveApplication({application_id}) expected 200 and an archived \
         record, got {status} with {archived:?}"
    );
}

/// The one wave `wave_id` names, as `ListWaves` reports it.
async fn listed(mgn: &Mgn, case: &str, wave_id: &str) -> Value {
    let (status, body) = mgn
        .call("ListWaves", &json!({"filters": {"waveIDs": [wave_id]}}))
        .await;
    assert_eq!(
        status, LIST_STATUS,
        "case {case:?}: ListWaves expected {LIST_STATUS}, got {status} with {body:?}"
    );
    let items = body["items"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        items.len(),
        1,
        "case {case:?}: ListWaves must report exactly {wave_id:?}, got {body:?}"
    );
    items[0].clone()
}

/// The `waveID`s `ListWaves` selects with the `isArchived` filter set to `archived`.
async fn ids_archived(mgn: &Mgn, case: &str, archived: bool) -> Vec<String> {
    let (status, body) = mgn
        .call("ListWaves", &json!({"filters": {"isArchived": archived}}))
        .await;
    assert_eq!(
        status, LIST_STATUS,
        "case {case:?}: ListWaves expected {LIST_STATUS}, got {status} with {body:?}"
    );
    body["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|item| item["waveID"].as_str().map(ToString::to_string))
        .collect()
}

/// Whether the stored wave `wave_id` names in `account` is archived, read straight off the
/// store for a case whose refusal leaves no operation able to report it.
fn stored_is_archived(mgn: &Mgn, case: &str, account: &str, wave_id: &str) -> bool {
    mgn.store()
        .lock()
        .wave_of(account, wave_id)
        .unwrap_or_else(|| panic!("case {case:?}: {wave_id:?} is in the store"))
        .is_archived
}

/// Put `count` applications in the wave and archive each of them, so the wave holds
/// applications but none of them is active — the state a wave must be in to be archived.
async fn archived_applications_in(mgn: &Mgn, case: &str, wave_id: &str, count: usize) {
    for index in 0..count {
        let application_id = create_application(mgn, case, &format!("{case} app {index}")).await;
        associate(
            mgn,
            case,
            &json!({"waveID": wave_id, "applicationIDs": [application_id.clone()]}),
        )
        .await;
        archive_application(mgn, case, &application_id).await;
    }
}

/// RULE: an archived wave is restored — the status is recorded on the stored record, nothing
/// else about it moves, and every reader of the wave reports what the unarchive answered.
#[tokio::test]
async fn unarchiving_records_the_status_on_the_record_every_reader_reports() {
    for Case {
        case,
        create: request,
        archived_applications,
        names_the_account,
        cycles,
    } in unarchival_cases()
    {
        let mgn = Mgn::new();
        mgn.initialize().await;

        let wave_id = create_wave_from(&mgn, case, &request).await;
        archived_applications_in(&mgn, case, &wave_id, archived_applications).await;
        let unarchive_request = if names_the_account {
            json!({"waveID": wave_id, "accountID": EMULATOR_ACCOUNT})
        } else {
            json!({"waveID": wave_id})
        };

        for cycle in 0..cycles {
            archive_wave(&mgn, case, &json!({"waveID": wave_id})).await;
            let archived = listed(&mgn, case, &wave_id).await;

            let (status, restored) = unarchive_wave(&mgn, &unarchive_request).await;
            assert_eq!(
                status, UNARCHIVE_STATUS,
                "case {case:?} cycle {cycle}: UnarchiveWave expected {UNARCHIVE_STATUS}, got \
                 {status} with {restored:?}"
            );
            assert_eq!(
                restored["isArchived"],
                json!(false),
                "case {case:?} cycle {cycle}: the restored record reports isArchived false, got \
                 {restored:?}"
            );

            // Only the archival status and the instant the record was last modified move —
            // the wave's aggregated status, whose `totalApplications` counts the applications
            // it holds, included.
            for member in [
                "waveID",
                "arn",
                "name",
                "description",
                "tags",
                "creationDateTime",
                "waveAggregatedStatus",
            ] {
                assert_eq!(
                    restored.get(member),
                    archived.get(member),
                    "case {case:?} cycle {cycle}: unarchiving must leave {member} as it stood \
                     ({:?}), got {:?}",
                    archived.get(member),
                    restored.get(member)
                );
            }
            assert_eq!(
                restored["waveAggregatedStatus"]["totalApplications"].as_u64(),
                u64::try_from(archived_applications).ok(),
                "case {case:?} cycle {cycle}: the restored wave still counts the applications it \
                 holds, got {:?}",
                restored["waveAggregatedStatus"]
            );
            // The model's `ISO8601DatetimeString`: 19..32 characters ending in `Z`. The
            // fraction is padded to a fixed width, so these strings order as their instants
            // do and the record was last modified no earlier than it was archived.
            let last_modified = restored["lastModifiedDateTime"]
                .as_str()
                .unwrap_or("<absent>")
                .to_string();
            assert!(
                (19..=32).contains(&last_modified.len()) && last_modified.ends_with('Z'),
                "case {case:?} cycle {cycle}: lastModifiedDateTime must be an ISO8601 ...Z string \
                 of 19..32 characters, got {last_modified:?}"
            );
            let archived_at = archived["lastModifiedDateTime"].as_str().unwrap_or("<absent>");
            assert!(
                last_modified.as_str() >= archived_at,
                "case {case:?} cycle {cycle}: the unarchive records when it happened, no earlier \
                 than the archive {archived_at:?}, got {last_modified:?}"
            );

            // Every reader agrees with the record the unarchive answered.
            let after = listed(&mgn, case, &wave_id).await;
            assert_eq!(
                after, restored,
                "case {case:?} cycle {cycle}: ListWaves must report the record UnarchiveWave \
                 answered ({restored:?}), got {after:?}"
            );
            let archived_ids = ids_archived(&mgn, case, true).await;
            let unarchived_ids = ids_archived(&mgn, case, false).await;
            assert!(
                unarchived_ids.contains(&wave_id),
                "case {case:?} cycle {cycle}: the isArchived=false filter must select \
                 {wave_id:?}, got {unarchived_ids:?}"
            );
            assert!(
                !archived_ids.contains(&wave_id),
                "case {case:?} cycle {cycle}: the isArchived=true filter must not select \
                 {wave_id:?}, got {archived_ids:?}"
            );
        }
    }
}

/// RULE: a `waveID` that names none of the account's ARCHIVED waves is the modelled
/// missing-resource refusal, and the store is left exactly as it was: an id nothing holds, a
/// wave another account holds, a wave that was never archived and a wave this operation has
/// just restored are the same refusal.
#[tokio::test]
async fn a_wave_id_naming_no_archived_wave_of_the_account_is_refused() {
    let case = "no archived wave";
    let mgn = Mgn::new();
    mgn.initialize().await;

    // One wave restored through the operation under test, so the row below asks for a status
    // the record already carries.
    let restored_id = create_wave_from(&mgn, case, &json!({"name": "restored"})).await;
    archive_wave(&mgn, case, &json!({"waveID": restored_id})).await;
    let (status, restored) = unarchive_wave(&mgn, &json!({"waveID": restored_id})).await;
    assert_eq!(
        (status, restored["isArchived"].as_bool()),
        (UNARCHIVE_STATUS, Some(false)),
        "case {case:?}: the first UnarchiveWave expected {UNARCHIVE_STATUS} and an active \
         record, got {status} with {restored:?}"
    );
    let restored_record = listed(&mgn, case, &restored_id).await;

    // A wave that was never archived at all.
    let never_archived_id = create_wave_from(&mgn, case, &json!({"name": "never archived"})).await;
    let never_archived_record = listed(&mgn, case, &never_archived_id).await;

    // An ARCHIVED wave of ANOTHER account is not this account's to restore, exactly as an id
    // nothing holds is not. No sequence of calls can put it there, so it is seeded.
    let other_account_wave = "wave-00000000000000002";
    {
        let store = mgn.store();
        let mut state = store.lock();
        let stored = state.insert_wave(Wave {
            wave_id: other_account_wave.to_string(),
            arn: format!("arn:aws:mgn:{REGION}:{OTHER_ACCOUNT}:wave/{other_account_wave}"),
            name: "another account's wave".to_string(),
            is_archived: true,
            account_id: OTHER_ACCOUNT.to_string(),
            ..Wave::default()
        });
        assert!(stored, "seeding the other account's wave must store it");
    }

    let rows: Vec<(&str, &str)> = vec![
        ("a waveID nothing holds", ABSENT_WAVE_ID),
        ("an archived wave another account holds", other_account_wave),
        ("a wave that was never archived", &never_archived_id),
        ("a wave that is unarchived already", &restored_id),
    ];

    for (row, requested) in rows {
        let (status, error_type, answer) = mgn
            .call_reporting_error_type("UnarchiveWave", &json!({"waveID": requested}))
            .await;
        assert_eq!(
            (status, error_code(&answer)),
            (NOT_FOUND_STATUS, NOT_FOUND),
            "case {row:?}: expected {NOT_FOUND_STATUS} {NOT_FOUND}, got {status} with {answer:?}"
        );
        assert_eq!(
            error_type.as_deref().map(|value| value
                .rsplit_once('#')
                .map_or(value, |(_namespace, name)| name)
                .to_string()),
            Some(NOT_FOUND.to_string()),
            "case {row:?}: the answer's error type header must name {NOT_FOUND}, got \
             {error_type:?}"
        );
        // The refusal names the kind and the id the request asked for.
        assert_eq!(
            answer["message"].as_str(),
            Some(format!("Wave with Id: '{requested}' was not found").as_str()),
            "case {row:?}: the refusal names the kind and the requested id, got {:?}",
            answer["message"]
        );
        assert_eq!(
            (
                answer["resourceId"].as_str(),
                answer["resourceType"].as_str()
            ),
            (Some(requested), Some(WAVE_RESOURCE_TYPE)),
            "case {row:?}: the refusal names the requested id and its kind, got {answer:?}"
        );
    }

    // Refused whole: each record is exactly what it was, timestamp included, and the other
    // account's wave is still archived.
    assert_eq!(
        listed(&mgn, case, &restored_id).await,
        restored_record,
        "case {case:?}: a refused unarchive must leave the record exactly as it was"
    );
    assert_eq!(
        listed(&mgn, case, &never_archived_id).await,
        never_archived_record,
        "case {case:?}: a refused unarchive must leave a never-archived record exactly as it was"
    );
    assert!(
        stored_is_archived(&mgn, case, OTHER_ACCOUNT, other_account_wave),
        "case {case:?}: a refused unarchive must not restore another account's wave"
    );
}

/// RULE: the account gate is read ahead of the record — an account this service is not
/// initialized in is told so, whichever `waveID` the request names, and nothing is restored.
#[tokio::test]
async fn an_uninitialized_account_is_refused_before_the_wave_is_read() {
    let case = "account gate";
    let mgn = Mgn::new();
    mgn.initialize().await;
    let wave_id = create_wave_from(&mgn, case, &json!({"name": "known"})).await;
    archive_wave(&mgn, case, &json!({"waveID": wave_id})).await;

    // An account this emulator does not serve has nothing initialized for it.
    let (status, answer) = unarchive_wave(
        &mgn,
        &json!({"waveID": wave_id, "accountID": OTHER_ACCOUNT}),
    )
    .await;
    assert_eq!(
        (status, error_code(&answer)),
        (UNINITIALIZED_STATUS, UNINITIALIZED),
        "case {case:?}: an account this emulator does not serve must be refused by the gate, got \
         {status} with {answer:?}"
    );

    // Taking the served account's initialization back out closes the gate for it too, and
    // the gate answers ahead of the id: even a request naming nothing refused for the id.
    mgn.withdraw_initialization();
    for (row, requested) in [
        ("an archived wave the account holds", wave_id.as_str()),
        ("a waveID nothing holds", ABSENT_WAVE_ID),
    ] {
        let (status, answer) = unarchive_wave(&mgn, &json!({"waveID": requested})).await;
        assert_eq!(
            (status, error_code(&answer)),
            (UNINITIALIZED_STATUS, UNINITIALIZED),
            "case {row:?}: expected {UNINITIALIZED_STATUS} {UNINITIALIZED}, got {status} with \
             {answer:?}"
        );
    }
    assert!(
        stored_is_archived(&mgn, case, EMULATOR_ACCOUNT, &wave_id),
        "case {case:?}: a request the account gate refused must restore nothing"
    );
}
