// SPDX-License-Identifier: CC0-1.0

//! WHAT A DIRECTORY ID ANSWERS ONCE THE ACCOUNT HOLDS NO DIRECTORY UNDER IT, driven end to end
//! over HTTP.
//!
//! Every case goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: DirectoryService_20150416.<Operation>` and an `awsJson1_1` body, dispatched by
//! the multi-service router (the harness is `crate::harness`). Nothing a response claims is read
//! from the state struct, so an answer that is not computed from persisted state cannot pass.
//!
//! RULE: a directory id resolves while, and only while, the account holds a directory under it.
//! This service keeps NO memory of an id it once issued, so once the teardown chain a delete
//! starts has run out, every call naming that id — a reporting read merely SCOPED by it as much
//! as one whose subject the directory is — is refused with the modelled not-found error
//! (`EntityDoesNotExistException`, HTTP 400, `smithy_query(query="operation",
//! operation="DescribeDirectories,DescribeSnapshots,ListSchemaExtensions")`) in exactly the
//! words an id the account was NEVER issued draws: the two absences are one answer, because
//! neither id names an entity of the account. That refusal is what ENDS a delete-and-wait
//! client's poll — the look before it reports a stage of the teardown chain, the look after it
//! reports that there is nothing under the id.
//!
//! The rows differ along what the rule generalises over: the create that persisted the directory
//! (and so its type, size and edition), the read the id arrives at and the member it arrives on
//! (a filter LIST against a single scope member), and how the id came to name nothing (a
//! directory deleted and torn down, versus a well-formed id no directory was ever minted under).
//!
//! Neighbours, so no rule is pinned twice: `reads_scoped_by_a_deleted_directory` owns WHICH
//! reads resolve a directory id at all, `teardown_settles_at_a_clients_poll_cadence` owns what
//! ONE late probe of the teardown is told, and `directory_deletion` owns what a teardown takes
//! with it. What is this suite's own is that the deleted id and the never-issued id are answered
//! in the SAME words, and that the poll a delete-and-wait client runs terminates on them.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, creates, ok, poll_until_reported, service, string, POLL_DEADLINE};

/// Well-formed `DirectoryId`s (`^d-[0-9a-f]{10}$`) no directory of this account is ever minted
/// under, so each reaches a read as an id the account holds no directory under for the OTHER
/// reason. Varied along their digits, so no case can pass by matching one value.
const NEVER_ISSUED: [&str; 3] = ["d-0000000000", "d-ffffffffff", "d-7c6b5a4938"];

/// The stages of the teardown chain a delete owes, as the modelled `DirectoryStage` enum
/// declares them (`smithy_query(query="shape",shape="DirectoryStage")`): the values a look taken
/// while the chain still runs may report.
const TEARDOWN_STAGES: [&str; 2] = ["Deleting", "Deleted"];

/// One read the id under test arrives at: the operation, the input member it arrives on, and
/// whether that member is a filter LIST rather than a single id.
struct Read {
    operation: &'static str,
    member: &'static str,
    filter: bool,
}

/// The reads this suite asks of an id: the account's own inventory, filtered by the id, and two
/// listings whose whole scope the id is.
const READS: [Read; 3] = [
    Read {
        operation: "DescribeDirectories",
        member: "DirectoryIds",
        filter: true,
    },
    Read {
        operation: "DescribeSnapshots",
        member: "DirectoryId",
        filter: false,
    },
    Read {
        operation: "ListSchemaExtensions",
        member: "DirectoryId",
        filter: false,
    },
];

/// The row's request for one directory id.
fn request(read: &Read, directory_id: &str) -> Value {
    if read.filter {
        json!({ read.member: [directory_id] })
    } else {
        json!({ read.member: directory_id })
    }
}

/// What a refusal of `directory_id` states, with everything per-call taken out of it: the id the
/// request sent becomes a placeholder and the request id the service appends is cut off, so two
/// refusals of two different ids can be compared word for word.
fn worded(message: &str, directory_id: &str) -> String {
    let stated = message.split(" : RequestId:").next().unwrap_or(message);
    stated.replace(directory_id, "<the id the request sent>")
}

/// The status, the modelled error code and the worded refusal `read` answers for `directory_id`.
async fn refusal(
    router: &MultiServiceRouter,
    read: &Read,
    directory_id: &str,
    case: &str,
) -> (u16, String, String) {
    let (status, parsed) = call(router, read.operation, request(read, directory_id)).await;
    assert_eq!(
        status,
        400,
        "case {case:?}: expected {operation} to refuse an id the account holds no directory \
         under, got {status} with {parsed}",
        operation = read.operation
    );
    let code = string(&parsed, "__type", case);
    let message = string(&parsed, "Message", case);
    assert!(
        message.contains(directory_id),
        "case {case:?}: expected the refusal to name the id the request sent, got {parsed}"
    );
    (status, code, worded(&message, directory_id))
}

/// The stage `DescribeDirectories` reports for `directory_id`, or `None` once the account holds
/// no directory under it — which that read states with the modelled not-found refusal.
async fn reported_stage(
    router: &MultiServiceRouter,
    directory_id: &str,
    case: &str,
) -> Option<String> {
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
            "case {case:?}: expected the modelled not-found refusal for {directory_id}, got \
             {parsed}"
        );
        return None;
    }
    assert_eq!(
        status, 200,
        "case {case:?}: expected the read of {directory_id} to be served or refused as absent, \
         got {status} with {parsed}"
    );
    parsed["DirectoryDescriptions"]
        .as_array()
        .and_then(|page| page.first().cloned())
        .map(|described| string(&described, "Stage", case))
}

/// RULE (above): once the teardown chain has run out, every read scoped by the deleted id is
/// refused in exactly the words an id the account was never issued draws — and that refusal is
/// what a delete-and-wait client's poll settles on.
#[tokio::test]
async fn a_deleted_id_and_one_never_issued_are_refused_in_the_same_words() {
    let router = service();

    // A control directory, created first and never deleted, so no answer below can be about the
    // account emptying.
    let control = ok(
        &router,
        "CreateDirectory",
        crate::directory_lifecycle::minimal_create("control.resolve.example.com"),
        "the control directory",
    )
    .await;
    let control = string(&control, "DirectoryId", "the control directory");

    // One directory per create this control plane answers EARLY, so the rule is graded over the
    // directory types whose record a teardown takes away rather than over one of them.
    let mut ids: Vec<(&'static str, String)> = Vec::new();
    for (case, operation, body) in creates("doomed.resolve.example.com") {
        let created = ok(&router, operation, body, case).await;
        ids.push((case, string(&created, "DirectoryId", case)));
    }

    // Every delete is ordered first, so the chains run side by side rather than one after the
    // other, and the poll below costs one chain for all of them.
    for (case, id) in &ids {
        ok(
            &router,
            "DeleteDirectory",
            json!({ "DirectoryId": id }),
            case,
        )
        .await;
        // The look a client takes straight after the delete still reports the record, in a stage
        // of the chain the teardown owes: the refusal below is the END of that chain and not an
        // answer the delete gave at once.
        let accepted = reported_stage(&router, id, case).await;
        assert!(
            accepted
                .as_deref()
                .is_some_and(|stage| TEARDOWN_STAGES.contains(&stage)),
            "case {case:?}: expected the look straight after the delete to report a stage of the \
             teardown, got {accepted:?}"
        );
    }

    for (case, id) in &ids {
        let id = id.as_str();
        // The poll a delete-and-wait client runs: it waits for the CONDITION — the account
        // holding no directory under the id — rather than for a span of time, and what ends it
        // is the refusal.
        let settled = poll_until_reported(
            case,
            &format!("the poll of {id} to be told the account holds no directory under it"),
            POLL_DEADLINE,
            || reported_stage(&router, id, case),
            Option::is_none,
        )
        .await;
        assert_eq!(
            settled, None,
            "case {case:?}: expected the poll of {id} to settle on the not-found refusal, got \
             {settled:?}"
        );

        // And every read scoped by the id answers it exactly as it answers an id the account was
        // never issued: same status, same modelled code, same sentence.
        for read in &READS {
            let deleted = refusal(&router, read, id, case).await;
            for never in NEVER_ISSUED {
                let unissued = refusal(
                    &router,
                    read,
                    never,
                    &format!("{case}, the id {never} no directory was ever minted under"),
                )
                .await;
                assert_eq!(
                    deleted,
                    unissued,
                    "case {case:?}: expected {operation} to answer the deleted {id} and the \
                     never-issued {never} in the same words, got {deleted:?} and {unissued:?}",
                    operation = read.operation
                );
            }
        }
    }

    // The control directory went through none of it: every read of it is still served, so the
    // refusals above are about the deleted ids and not about the store.
    for read in &READS {
        let answer = ok(
            &router,
            read.operation,
            request(read, &control),
            "the control directory",
        )
        .await;
        assert!(
            answer.get("__type").is_none(),
            "case \"the control directory\": expected {operation} to serve a directory the \
             account holds, got {answer}",
            operation = read.operation
        );
    }
    assert_eq!(
        reported_stage(&router, &control, "the control directory")
            .await
            .as_deref(),
        Some(crate::harness::STAGE_ACTIVE),
        "case \"the control directory\": expected the untouched directory to still be reported"
    );
}
