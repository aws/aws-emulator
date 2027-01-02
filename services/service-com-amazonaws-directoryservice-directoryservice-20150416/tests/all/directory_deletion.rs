// SPDX-License-Identifier: CC0-1.0

//! The teardown `DeleteDirectory` starts, driven end to end over HTTP.
//!
//! Every case goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: DirectoryService_20150416.<Operation>` and an `awsJson1_1` body,
//! dispatched by the multi-service router (the harness is the sibling suite's, reached as
//! `crate::directory_lifecycle::<item>`). Nothing a RESPONSE claims is read from the state
//! struct, so an answer that is not computed from persisted state cannot pass.
//!
//! The rule under test, asserted over a TABLE of directories rather than one recorded call:
//! a delete takes the directory OUT OF SERVICE inside the call and its record through the
//! CHAIN the teardown owes. Everything the directory was given is released by the time the
//! delete answers — the interfaces its servers answered on and the group they sat behind, in
//! the service that owns them (`crate::directory_server_interfaces` and
//! `crate::directory_network_release` assert that half), and the entry the data plane reads —
//! and the record is then reported in the stages the modelled `DirectoryStage` declares for a
//! directory being taken away: `Deleting` on the FIRST look after the delete, with nothing
//! waited for, then `Deleted`, and only once that chain has run out does the account stop
//! naming the directory at all.
//!
//! That is what a delete-and-wait client reads its own deletion off: the stages tell it the
//! teardown is still running, and once the chain has run out every call naming the id — the
//! reads SCOPED by it included — draws the modelled not-found refusal, because the account holds
//! no directory under the id any more and this service keeps no memory of an id it once issued.
//! A delete of a directory whose teardown is already running finds nothing left to take away and
//! is refused the same way.
//!
//! The rows differ along what the three creates persist — create operation, directory type,
//! size, edition and network type — and every pass keeps a control directory in the same
//! store, so a teardown is shown to be per-directory rather than per-store.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ad_connector::{connect_directory, minimal_connect};
use crate::directory_lifecycle::{
    await_in_service, call, create_directory, describe_all, descriptions, minimal_create, ok,
    service, string, BUILD_LOOK_AGAIN, BUILD_LOOK_ATTEMPTS, PASSWORD, STAGE_ACTIVE,
};
use crate::microsoft_ad::{create_microsoft_ad, minimal_microsoft_ad};

/// The stages the modelled `DirectoryStage` declares for a directory being taken away, in
/// the order a teardown walks them: a look at a directory whose delete has been answered
/// reports one of these until the record leaves the account altogether.
pub(crate) const TEARDOWN_STAGES: [&str; 2] = ["Deleting", "Deleted"];

/// Well-formed `DirectoryId`s (`^d-[0-9a-f]{10}$`) no directory of this account is ever minted
/// under, so each one reaches a read as a value the account has NEVER held — neither stored nor
/// deleted. Varied along their digits, so no case can pass by matching one value.
const NEVER_ISSUED: [&str; 3] = ["d-0000000000", "d-ffffffffff", "d-1234abcdef"];

/// One row of the directory table: how the directory is created.
struct Row {
    case: &'static str,
    operation: &'static str,
    body: Value,
}

/// Create the row's directory through whichever create operation it names.
async fn create(router: &MultiServiceRouter, row: &Row) -> String {
    match row.operation {
        "CreateMicrosoftAD" => create_microsoft_ad(router, row.body.clone(), row.case).await,
        "ConnectDirectory" => connect_directory(router, row.body.clone(), row.case).await,
        _ => create_directory(router, row.body.clone(), row.case).await,
    }
}

/// The table: rows differing along everything the three creates persist, so the rule is not
/// asserted on one shape of directory.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a minimal Simple AD directory",
            operation: "CreateDirectory",
            body: minimal_create("gone-simple.example.com"),
        },
        Row {
            case: "a large Simple AD directory with a dual-stack network",
            operation: "CreateDirectory",
            body: json!({
                "Name": "gone-large.example.com",
                "Password": PASSWORD,
                "Size": "Large",
                "NetworkType": "Dual-stack",
                "ShortName": "GONE"
            }),
        },
        Row {
            case: "a minimal Managed Microsoft AD directory",
            operation: "CreateMicrosoftAD",
            body: minimal_microsoft_ad("gone-corp.example.com"),
        },
        Row {
            case: "a Standard-edition Managed Microsoft AD directory",
            operation: "CreateMicrosoftAD",
            body: json!({
                "Name": "gone-standard.example.com",
                "Password": PASSWORD,
                "Edition": "Standard",
                "VpcSettings": {
                    "VpcId": "vpc-0a1b2c3d",
                    "SubnetIds": ["subnet-0a1b2c3d", "subnet-1a2b3c4d"]
                }
            }),
        },
        Row {
            case: "an AD Connector",
            operation: "ConnectDirectory",
            body: minimal_connect("gone-connected.example.com"),
        },
    ]
}

/// What `DescribeDirectories` answers for the one id `directory_id`: the description it
/// reports, or `None` once the account holds no directory under that id at all — which this
/// read states by reporting NOTHING under an id this account was issued, and by refusing one
/// it was never issued as an unresolved filter value.
async fn described_if_held(
    router: &MultiServiceRouter,
    directory_id: &str,
    case: &str,
) -> Option<Value> {
    let (status, parsed) = call(
        router,
        "DescribeDirectories",
        json!({ "DirectoryIds": [directory_id] }),
    )
    .await;
    if status == 400 {
        assert_eq!(
            parsed["__type"],
            json!("EntityDoesNotExistException"),
            "case {case:?}: expected the modelled not-found refusal for an id the account holds \
             no directory under, got {parsed}"
        );
        return None;
    }
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeDirectories to answer 200 for {directory_id}, got \
         {status} with {parsed}"
    );
    let page = descriptions(&parsed, case);
    assert!(
        page.len() <= 1,
        "case {case:?}: expected at most one description for {directory_id}, got {page:?}"
    );
    page.first().cloned()
}

/// The `Stage` `DescribeDirectories` reports for `directory_id`, or `None` once the account
/// no longer holds the directory at all.
async fn reported_stage(
    router: &MultiServiceRouter,
    directory_id: &str,
    case: &str,
) -> Option<String> {
    described_if_held(router, directory_id, case)
        .await
        .map(|described| string(&described, "Stage", case))
}

/// `DeleteDirectory`, asserting it answers 200 with the id it was asked about.
///
/// `pub(crate)` because the sibling suite `polled_lifecycles` ends the life of the directory
/// it drives through this same delete (see [`refused_with`]).
pub(crate) async fn delete(router: &MultiServiceRouter, directory_id: &str, case: &str) {
    let answer = ok(
        router,
        "DeleteDirectory",
        json!({ "DirectoryId": directory_id }),
        case,
    )
    .await;
    assert_eq!(
        answer["DirectoryId"],
        json!(directory_id),
        "case {case:?}: expected the delete to report the id it was asked about, got {answer}"
    );
}

/// Look again until the account holds no record for `directory_id` at all, answering the
/// teardown stages seen on the way in the order they were first seen.
///
/// The chain a delete owes IS a clock-owed transition — the delete is answered while the
/// directory's resources are still being released — so a case that needs the teardown
/// FINISHED polls for that condition instead of waiting a fixed time for it, on the same
/// generous bound a case that needs a build finished uses.
///
/// Every stage seen on the way must be one the teardown walks: a directory a delete has been
/// answered for never reports a stage of any other chain.
///
/// `pub(crate)` because every sibling suite that asserts what is gone once a directory is
/// gone has to let that chain run out first.
pub(crate) async fn await_teardown(
    router: &MultiServiceRouter,
    directory_id: &str,
    case: &str,
) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for _ in 0..BUILD_LOOK_ATTEMPTS {
        match reported_stage(router, directory_id, case).await {
            None => return seen,
            Some(stage) => {
                let at = TEARDOWN_STAGES.iter().position(|walked| *walked == stage);
                let at = at.unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected {directory_id} to report a stage of its own \
                         teardown while the delete is being carried out, got {stage:?}"
                    )
                });
                if let Some(previous) = seen.last() {
                    let before = TEARDOWN_STAGES
                        .iter()
                        .position(|walked| walked == previous)
                        .expect("a stage already recorded is one of the teardown's");
                    assert!(
                        at >= before,
                        "case {case:?}: expected the teardown to walk its stages in order, saw \
                         {stage:?} after {previous:?}"
                    );
                }
                if seen.last().map(String::as_str) != Some(stage.as_str()) {
                    seen.push(stage);
                }
            }
        }
        tokio::time::sleep(BUILD_LOOK_AGAIN).await;
    }
    panic!(
        "case {case:?}: expected the teardown of {directory_id} to run out and the account to \
         stop naming it, stages seen {seen:?}"
    )
}

/// Read the account's UNFILTERED inventory and answer the stage it reports for
/// `directory_id`, or `None` when it does not name the directory at all.
///
/// Read from the unfiltered listing, in ONE call, so the stage and the account still naming
/// the directory are the same observation.
///
/// `pub(crate)` because the sibling suite `polled_lifecycles` reads the same inventory for the
/// directory it drives through its whole life (see [`refused_with`]).
pub(crate) async fn stage_in_the_inventory(
    router: &MultiServiceRouter,
    directory_id: &str,
    case: &str,
) -> Option<String> {
    describe_all(router, case)
        .await
        .into_iter()
        .find(|described| string(described, "DirectoryId", case) == directory_id)
        .map(|described| string(&described, "Stage", case))
}

/// This service's refusal envelope: the diagnostic, then the call's OWN request id — which is
/// the one the body reports, never a value written into a case.
fn with_request_id(diagnostic: &str, request_id: &str) -> String {
    format!("{diagnostic} : RequestId: {request_id}")
}

/// Assert that `operation` with `body` is refused HTTP 400 / `EntityDoesNotExistException`
/// with `diagnostic` followed by the request id the refusal itself reports.
///
/// `pub(crate)` because the sibling suite `polled_lifecycles` ends the life of a directory it
/// drives on the same two refusal classes, and the sentences they carry are the ones below.
pub(crate) async fn refused_with(
    router: &MultiServiceRouter,
    operation: &str,
    body: Value,
    diagnostic: &str,
    case: &str,
) {
    let (status, parsed) = call(router, operation, body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected {operation} to be refused, got {status} with {parsed}"
    );
    assert_eq!(
        parsed["__type"],
        json!("EntityDoesNotExistException"),
        "case {case:?}: expected the modelled not-found refusal from {operation}, got {parsed}"
    );
    let request_id = string(&parsed, "RequestId", case);
    assert_eq!(
        string(&parsed, "Message", case),
        with_request_id(diagnostic, &request_id),
        "case {case:?}: expected {operation} to state the not-found sentence for the id the \
         request named, got {parsed}"
    );
}

/// The sentence a call whose subject has to be a directory this account holds is refused
/// with, for the id the REQUEST named (`state::no_such_directory`). `pub(crate)` for the
/// sibling suite that ends a directory's life on the same class (see [`refused_with`]).
pub(crate) fn does_not_exist(directory_id: &str) -> String {
    format!("Directory: '{directory_id}' does not exist.")
}

/// The sentence a reporting call FILTERED by ids the account has never held is refused with,
/// naming those ids (`state::invalid_directory_ids`). `pub(crate)` for the sibling suite that
/// tells the two classes apart the same way (see [`refused_with`]).
pub(crate) fn invalid_directory_ids(directory_ids: &[&str]) -> String {
    format!("Invalid directory ID(s): {}.", directory_ids.join(","))
}

/// Every call of this slice whose subject has to be a directory the account holds, named by
/// `DirectoryId`, for the id `directory_id`: each of them must refuse an id whose directory
/// is gone, with the sentence for an id that resolves to no directory
/// (`state::no_such_directory`).
fn calls_needing_a_live_directory(directory_id: &str) -> Vec<(&'static str, Value)> {
    vec![
        ("DeleteDirectory", json!({ "DirectoryId": directory_id })),
        ("GetSnapshotLimits", json!({ "DirectoryId": directory_id })),
        (
            "CreateSnapshot",
            json!({ "DirectoryId": directory_id, "Name": "after-the-delete" }),
        ),
        (
            "CreateAlias",
            json!({ "DirectoryId": directory_id, "Alias": "revived" }),
        ),
    ]
}

/// The calls of the TAG family for the same id, which take it as a `ResourceId`: they are
/// refused too, with that family's own sentence for an identifier that resolves to no
/// resource (`state::invalid_resource_id`, whose wording `crate::error_envelopes` pins), so
/// what is asserted here is that the directory is gone for them as well.
fn tag_calls(directory_id: &str) -> Vec<(&'static str, Value)> {
    vec![
        ("ListTagsForResource", json!({ "ResourceId": directory_id })),
        (
            "AddTagsToResource",
            json!({
                "ResourceId": directory_id,
                "Tags": [{ "Key": "env", "Value": "dev" }],
            }),
        ),
        (
            "RemoveTagsFromResource",
            json!({ "ResourceId": directory_id, "TagKeys": ["owner"] }),
        ),
    ]
}

/// Assert that `operation` with `body` is refused HTTP 400 / `EntityDoesNotExistException`,
/// whatever the family's diagnostic says.
async fn refused_as_absent(
    router: &MultiServiceRouter,
    operation: &str,
    body: Value,
    case: &str,
) {
    let (status, parsed) = call(router, operation, body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected {operation} to be refused, got {status} with {parsed}"
    );
    assert_eq!(
        parsed["__type"],
        json!("EntityDoesNotExistException"),
        "case {case:?}: expected the modelled not-found refusal from {operation}, got {parsed}"
    );
}

#[tokio::test]
async fn a_delete_reports_the_stages_of_its_teardown_and_then_the_account_names_nothing() {
    let router = service();
    let rows = rows();

    // The control directory is created first and never deleted, so every assertion below
    // is about the row's own directory rather than about the store emptying.
    let control = create_directory(
        &router,
        minimal_create("control.example.com"),
        "the control directory",
    )
    .await;
    let mut ids: Vec<(&Row, String)> = Vec::new();
    for row in &rows {
        ids.push((row, create(&router, row).await));
    }
    for (row, id) in &ids {
        await_in_service(&router, id, row.case).await;
    }

    for (row, id) in &ids {
        let case = row.case;
        // The directory is in service before the delete, so the directory the delete takes
        // away is one that really was being served.
        assert_eq!(
            reported_stage(&router, id, case).await.as_deref(),
            Some(STAGE_ACTIVE),
            "case {case:?}: expected the directory to be in service before the delete"
        );
        // A tag, so the record the delete takes away is one with content of its own: what
        // hangs off a directory goes when the directory does.
        ok(
            &router,
            "AddTagsToResource",
            json!({ "ResourceId": id, "Tags": [{ "Key": "owner", "Value": "platform" }] }),
            case,
        )
        .await;

        delete(&router, id, case).await;

        // The FIRST read after the delete, with nothing waited for: the directory is still
        // named, in the first stage of the chain its teardown owes, which is what tells a
        // delete-and-wait client its own delete is still being carried out.
        assert_eq!(
            reported_stage(&router, id, case).await.as_deref(),
            Some(TEARDOWN_STAGES[0]),
            "case {case:?}: expected the first read after the delete to report the teardown's \
             own first stage"
        );
        // A delete of a directory whose teardown is already running finds nothing left to
        // take away, and is refused the way a delete of an id that was never there is.
        refused_with(
            &router,
            "DeleteDirectory",
            json!({ "DirectoryId": id }),
            &does_not_exist(id),
            case,
        )
        .await;

        // The chain then runs out, walking the stages the model declares for it, and the
        // account stops naming the directory.
        let walked = await_teardown(&router, id, case).await;
        assert_eq!(
            walked.first().map(String::as_str),
            Some(TEARDOWN_STAGES[0]),
            "case {case:?}: expected the teardown to start at {:?}, saw {walked:?}",
            TEARDOWN_STAGES[0]
        );

        // Every call whose subject has to be a live directory is refused from then on, with
        // the sentence for an id that resolves to no directory and the refusal's own request
        // id.
        for (operation, body) in calls_needing_a_live_directory(id) {
            refused_with(&router, operation, body, &does_not_exist(id), case).await;
        }
        // ...and the tag calls, which name the same id as a RESOURCE, are refused too: the
        // tags that hung off the directory went with it.
        for (operation, body) in tag_calls(id) {
            refused_as_absent(&router, operation, body, case).await;
        }

        // The id now names no directory of this account, so the reporting call filtered by
        // it is refused as the unresolved filter value it has become — the answer a
        // delete-and-wait client's poll settles on — in the same words as an id no directory
        // of this account was ever minted under.
        for unresolved in [id.as_str(), NEVER_ISSUED[0]] {
            refused_with(
                &router,
                "DescribeDirectories",
                json!({ "DirectoryIds": [unresolved] }),
                &invalid_directory_ids(&[unresolved]),
                case,
            )
            .await;
        }
        // ...and the unfiltered inventory does not name it either.
        let inventory: Vec<String> = describe_all(&router, case)
            .await
            .iter()
            .map(|described| string(described, "DirectoryId", case))
            .collect();
        assert!(
            !inventory.contains(id),
            "case {case:?}: expected {id} to be absent from the account's inventory, got \
             {inventory:?}"
        );
        // The calls that must resolve the id to a live directory are refused on a later look
        // as well, in the same words.
        for (operation, body) in calls_needing_a_live_directory(id) {
            refused_with(&router, operation, body, &does_not_exist(id), case).await;
        }
    }

    // The control directory went through none of it: a teardown is the named directory's.
    assert_eq!(
        reported_stage(&router, &control, "the control directory")
            .await
            .as_deref(),
        Some(STAGE_ACTIVE),
        "case \"the control directory\": expected the untouched directory to still be in \
         service"
    );
}

#[tokio::test]
async fn the_account_names_the_directory_through_its_teardown_and_stops_when_it_runs_out() {
    let router = service();
    let rows = rows();

    let mut ids: Vec<(&Row, String)> = Vec::new();
    for row in &rows {
        ids.push((row, create(&router, row).await));
    }
    for (row, id) in &ids {
        await_in_service(&router, id, row.case).await;
    }

    // Each row's delete is followed through to the end of its own chain: what the account
    // names at each step is the point, so a row's stages are read before the next row's
    // delete starts.
    for (row, id) in &ids {
        let case = row.case;
        // The account's UNFILTERED inventory names the directory while it holds it, so what
        // the delete changes below is read off the same listing.
        assert_eq!(
            stage_in_the_inventory(&router, id, case).await.as_deref(),
            Some(STAGE_ACTIVE),
            "case {case:?}: expected the inventory to name the directory before the delete"
        );

        delete(&router, id, case).await;

        // The very next look at the unfiltered inventory still names the directory, in the
        // first stage of its teardown.
        let observed = stage_in_the_inventory(&router, id, case).await;
        assert_eq!(
            observed.as_deref(),
            Some(TEARDOWN_STAGES[0]),
            "case {case:?}: expected the first look after the delete to name {id} as \
             {:?}, got {observed:?}",
            TEARDOWN_STAGES[0]
        );

        // The chain reaches its SETTLED stage on the way out: the stage a client waiting for
        // the deletion to finish reads, rather than only the transient one.
        let walked = await_teardown(&router, id, case).await;
        assert!(
            walked.contains(&TEARDOWN_STAGES[1].to_string()),
            "case {case:?}: expected the teardown to reach {:?}, saw {walked:?}",
            TEARDOWN_STAGES[1]
        );

        // And once it has run out the account names the directory nowhere, on this look and
        // on any later one.
        for look in ["the look the chain ran out on", "a later look"] {
            let observed = stage_in_the_inventory(&router, id, case).await;
            assert_eq!(
                observed, None,
                "case {case:?}: expected {look} to name no stage for {id}, got {observed:?}"
            );
        }
        assert_eq!(
            reported_stage(&router, id, case).await,
            None,
            "case {case:?}: expected the record of {id} to stay gone"
        );
    }
}

#[tokio::test]
async fn a_deleted_id_is_an_unresolved_filter_value_just_like_one_never_minted() {
    let router = service();
    let case = "the two absences";
    let deleted = create_directory(&router, minimal_create("told-apart.example.com"), case).await;
    let kept = create_directory(&router, minimal_create("kept.example.com"), case).await;
    await_in_service(&router, &deleted, case).await;

    delete(&router, &deleted, case).await;
    // The chain the delete owes runs out, so the id below is one the account HAD rather than
    // one it is still taking away.
    await_teardown(&router, &deleted, case).await;

    // A reporting call FILTERED by ids resolves each one against the directories this account
    // HOLDS: an id whose directory it held and has since deleted names no entity any more, so it
    // is a value the caller has to fix exactly as one it was never issued is, and the refusal
    // names every such value in filter order and each of them once.
    //
    // The rows differ along which kinds of id the filter carries, how many of each, where the
    // unresolved ones sit in the list and whether a live id sits beside them.
    let never_a = NEVER_ISSUED[0];
    let never_b = NEVER_ISSUED[1];
    let never_c = NEVER_ISSUED[2];
    let gone = deleted.as_str();
    let live = kept.as_str();
    /// One filter row: the filter the request sends, the ids it must be refused over (none for
    /// a filter that is served) and the directories the served page must report.
    struct FilterRow<'a> {
        subject: &'static str,
        filter: Vec<&'a str>,
        unresolved: Vec<&'a str>,
        reported: Vec<&'a str>,
    }

    let rows: Vec<FilterRow<'_>> = vec![
        FilterRow {
            subject: "the id whose directory is gone, alone",
            filter: vec![gone],
            unresolved: vec![gone],
            reported: vec![],
        },
        FilterRow {
            subject: "the id whose directory is gone beside a live one",
            filter: vec![gone, live],
            unresolved: vec![gone],
            reported: vec![],
        },
        FilterRow {
            subject: "the id whose directory is gone, twice over, before a live one",
            filter: vec![gone, gone, live],
            unresolved: vec![gone],
            reported: vec![],
        },
        FilterRow {
            subject: "an id no directory was ever minted under, alone",
            filter: vec![never_a],
            unresolved: vec![never_a],
            reported: vec![],
        },
        FilterRow {
            subject: "an id no directory was ever minted under beside a live one",
            filter: vec![never_a, live],
            unresolved: vec![never_a],
            reported: vec![],
        },
        FilterRow {
            subject: "one of each kind, the gone id first",
            filter: vec![gone, never_b, live],
            unresolved: vec![gone, never_b],
            reported: vec![],
        },
        FilterRow {
            subject: "one of each kind, the never-minted id first",
            filter: vec![never_c, gone, never_a],
            unresolved: vec![never_c, gone, never_a],
            reported: vec![],
        },
        FilterRow {
            subject: "the same never-minted id twice, named once",
            filter: vec![never_b, never_b, live],
            unresolved: vec![never_b],
            reported: vec![],
        },
        FilterRow {
            subject: "the live id alone",
            filter: vec![live],
            unresolved: vec![],
            reported: vec![live],
        },
    ];

    for FilterRow {
        subject,
        filter,
        unresolved,
        reported,
    } in &rows
    {
        if unresolved.is_empty() {
            let answer = ok(
                &router,
                "DescribeDirectories",
                json!({ "DirectoryIds": filter }),
                subject,
            )
            .await;
            let named: Vec<String> = descriptions(&answer, subject)
                .iter()
                .map(|described| string(described, "DirectoryId", subject))
                .collect();
            assert_eq!(
                named,
                reported.iter().map(|id| (*id).to_string()).collect::<Vec<String>>(),
                "case {subject:?}: expected the page to report {reported:?} for filter \
                 {filter:?}, got {named:?}"
            );
        } else {
            refused_with(
                &router,
                "DescribeDirectories",
                json!({ "DirectoryIds": filter }),
                &invalid_directory_ids(unresolved),
                subject,
            )
            .await;
        }
    }

    // ...while for the calls that must resolve the id to a LIVE directory, the two absences are
    // one and the same answer: there is no directory to act on either way.
    for subject in [deleted.as_str(), NEVER_ISSUED[1]] {
        for (operation, body) in calls_needing_a_live_directory(subject) {
            refused_with(&router, operation, body, &does_not_exist(subject), case).await;
        }
        for (operation, body) in tag_calls(subject) {
            refused_as_absent(&router, operation, body, case).await;
        }
    }

    // The live directory beside them is untouched, and is still reported on its own.
    assert_eq!(
        reported_stage(&router, &kept, case).await.as_deref(),
        Some(STAGE_ACTIVE),
        "case {case:?}: expected the other directory to be untouched"
    );
}

#[tokio::test]
async fn what_describes_nothing_without_the_directory_goes_with_its_record() {
    let router = service();
    let case = "the cascade";
    let doomed =
        create_microsoft_ad(&router, minimal_microsoft_ad("doomed.example.com"), case).await;
    let kept = create_microsoft_ad(&router, minimal_microsoft_ad("kept.example.com"), case).await;
    for id in [&doomed, &kept] {
        await_in_service(&router, id, case).await;
    }

    // A snapshot OF each directory, so the one taken of the doomed directory is a record
    // that describes nothing once its directory's record is gone.
    let mut snapshots = Vec::new();
    for (directory_id, name) in [(&doomed, "doomed-nightly"), (&kept, "kept-nightly")] {
        let answer = ok(
            &router,
            "CreateSnapshot",
            json!({ "DirectoryId": directory_id, "Name": name }),
            case,
        )
        .await;
        snapshots.push(string(&answer, "SnapshotId", case));
    }

    delete(&router, &doomed, case).await;
    // The cascade follows the RECORD, and the record goes when the teardown chain runs out,
    // so the snapshot below is read for once the account holds no directory under the id.
    await_teardown(&router, &doomed, case).await;

    // The record is gone, and with it the snapshot taken of that directory.
    let (status, parsed) = call(
        &router,
        "DescribeSnapshots",
        json!({ "SnapshotIds": [&snapshots[0]] }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected a snapshot of the deleted directory to resolve to nothing, \
         got {status} with {parsed}"
    );
    // ...while the other directory's snapshot is untouched.
    let surviving = ok(
        &router,
        "DescribeSnapshots",
        json!({ "SnapshotIds": [&snapshots[1]] }),
        case,
    )
    .await;
    assert_eq!(
        surviving["Snapshots"]
            .as_array()
            .and_then(|infos| infos.first())
            .map(|info| info["SnapshotId"].clone()),
        Some(json!(&snapshots[1])),
        "case {case:?}: expected the other directory's snapshot to survive, got {surviving}"
    );
}
