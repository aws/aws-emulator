// SPDX-License-Identifier: CC0-1.0

//! WHAT A READ SCOPED BY THE ID OF A DELETED DIRECTORY ANSWERS, driven end to end over HTTP.
//!
//! Every case goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: DirectoryService_20150416.<Operation>` and an `awsJson1_1` body, dispatched
//! by the multi-service router (the harness is `crate::harness`). Nothing a response claims is
//! read from the state struct, so an answer that is not computed from persisted state cannot
//! pass.
//!
//! RULE: a reporting call that merely RESOLVES a directory id — the `DirectoryIds` filter over
//! the account's inventory, and every listing of the records held under one directory — resolves
//! that id against the directories the account HOLDS, so once the teardown a delete started has
//! run out the id names no entity at all and the call is refused with the modelled not-found
//! error, in the same words and with the same status as an id this account was NEVER issued:
//! this service keeps no memory of an id it once issued. That refusal is what a delete-and-wait
//! client's poll settles on. A call that ACTS on the directory, or whose subject the directory
//! itself is, is refused from the instant the account stops holding it.
//!
//! The rows differ along what the rule generalises over: the operation, the member the id
//! arrives on (a FILTER list against a single scope member), the kind of record the listing
//! reports, and whether the directory really held such a record before it was deleted.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::directory_deletion::{does_not_exist, refused_with};
use crate::harness::{
    call, delete_directory_and_wait, ok, poll_until_in_service, service, string,
};
use crate::microsoft_ad::{create_microsoft_ad, minimal_microsoft_ad};

/// Well-formed `DirectoryId`s (`^d-[0-9a-f]{10}$`) no directory of this account is ever minted
/// under, so each reaches a read as a value this account was never issued. Varied along their
/// digits, so no case can pass by matching one value.
const NEVER_ISSUED: [&str; 3] = ["d-0000000000", "d-ffffffffff", "d-9f8e7d6c5b"];

/// One row of the table: a reporting call scoped by a directory id.
struct Read {
    case: &'static str,
    /// The operation the row calls.
    operation: &'static str,
    /// The input member the directory id arrives on.
    member: &'static str,
    /// Whether that member is a FILTER list (`DirectoryIds`) rather than a single id.
    filter: bool,
    /// The output member carrying the records the call reports.
    reported: &'static str,
    /// Whether the directory below holds a record of this kind before it is deleted, so the
    /// empty answer after the delete is a record that WENT rather than one that never was.
    holds_a_record: bool,
}

/// The table: every reporting call of this service that resolves a directory id and answers
/// with a list of what is held under it. The input and output member names are the model's
/// (`smithy_query(query="operation",operation="DescribeDirectories,ListSchemaExtensions,\
/// DescribeSnapshots,DescribeTrusts,DescribeSharedDirectories,ListLogSubscriptions,\
/// ListADAssessments,DescribeEventTopics")`).
fn reads() -> Vec<Read> {
    vec![
        Read {
            case: "the account's inventory, filtered by the id",
            operation: "DescribeDirectories",
            member: "DirectoryIds",
            filter: true,
            reported: "DirectoryDescriptions",
            holds_a_record: true,
        },
        Read {
            case: "the directory's schema extensions",
            operation: "ListSchemaExtensions",
            member: "DirectoryId",
            filter: false,
            reported: "SchemaExtensionsInfo",
            holds_a_record: true,
        },
        Read {
            case: "the directory's snapshots",
            operation: "DescribeSnapshots",
            member: "DirectoryId",
            filter: false,
            reported: "Snapshots",
            holds_a_record: true,
        },
        Read {
            case: "the directory's trusts",
            operation: "DescribeTrusts",
            member: "DirectoryId",
            filter: false,
            reported: "Trusts",
            holds_a_record: true,
        },
        Read {
            case: "the directory's log subscription",
            operation: "ListLogSubscriptions",
            member: "DirectoryId",
            filter: false,
            reported: "LogSubscriptions",
            holds_a_record: true,
        },
        Read {
            case: "the shares consumer accounts hold on the directory",
            operation: "DescribeSharedDirectories",
            member: "OwnerDirectoryId",
            filter: false,
            reported: "SharedDirectories",
            holds_a_record: false,
        },
        Read {
            case: "the directory's assessments",
            operation: "ListADAssessments",
            member: "DirectoryId",
            filter: false,
            reported: "Assessments",
            holds_a_record: false,
        },
        Read {
            case: "the directory's event topic associations",
            operation: "DescribeEventTopics",
            member: "DirectoryId",
            filter: false,
            reported: "EventTopics",
            holds_a_record: false,
        },
    ]
}

/// The row's request for one directory id.
fn request(read: &Read, directory_id: &str) -> Value {
    if read.filter {
        json!({ read.member: [directory_id] })
    } else {
        json!({ read.member: directory_id })
    }
}

/// The list the row's call reports for `directory_id`, asserting the call was SERVED and that
/// it carries no page token — a page that reports nothing has no next one.
async fn reported(router: &MultiServiceRouter, read: &Read, directory_id: &str) -> Vec<Value> {
    let case = read.case;
    let answer = ok(router, read.operation, request(read, directory_id), case).await;
    let listed = answer[read.reported].as_array().cloned().unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected {operation} to report a {member} list, got {answer}",
            operation = read.operation,
            member = read.reported
        )
    });
    if listed.is_empty() {
        assert_eq!(
            answer["NextToken"],
            Value::Null,
            "case {case:?}: expected a page that reports nothing to carry no next token, got \
             {answer}"
        );
    }
    listed
}

/// Every record kind the deleted directory holds before the delete, so the listings asserted
/// empty afterwards are listings of records that really WENT.
async fn give_it_records(router: &MultiServiceRouter, directory_id: &str, case: &str) {
    ok(
        router,
        "CreateSnapshot",
        json!({ "DirectoryId": directory_id, "Name": "before-the-delete" }),
        case,
    )
    .await;
    ok(
        router,
        "StartSchemaExtension",
        json!({
            "DirectoryId": directory_id,
            "Description": "a Shoe-Size attribute",
            "LdifContent": "dn: CN=Shoe-Size,CN=Schema,CN=Configuration,DC=example,DC=com\n\
                            changetype: add\nobjectClass: attributeSchema\n",
            "CreateSnapshotBeforeSchemaExtension": false,
        }),
        case,
    )
    .await;
    ok(
        router,
        "CreateLogSubscription",
        json!({ "DirectoryId": directory_id, "LogGroupName": "/aws/directoryservice/doomed" }),
        case,
    )
    .await;
    ok(
        router,
        "CreateTrust",
        json!({
            "DirectoryId": directory_id,
            "RemoteDomainName": "peer.example.com",
            "TrustPassword": "Tru5t-P@ssword 1",
            "TrustDirection": "Two-Way",
        }),
        case,
    )
    .await;
}

/// RULE (above): a read scoped by the id of a directory this account held and has since deleted
/// is refused with the modelled not-found error, exactly as the same read scoped by an id this
/// account was never issued is.
#[tokio::test]
async fn a_read_scoped_by_a_deleted_directory_is_refused_as_an_id_that_names_nothing() {
    let router = service();
    let case = "a deleted directory";
    let reads = reads();

    // A control directory, created first and never deleted, so an empty answer below is about
    // the deleted id rather than about the account emptying.
    let control = create_microsoft_ad(
        &router,
        minimal_microsoft_ad("control.scoped.example.com"),
        "the control directory",
    )
    .await;
    let doomed = create_microsoft_ad(
        &router,
        minimal_microsoft_ad("doomed.scoped.example.com"),
        case,
    )
    .await;
    for id in [&control, &doomed] {
        poll_until_in_service(&router, id, case).await;
    }
    give_it_records(&router, &doomed, case).await;

    // Before the delete, every row the table marks as holding a record reports one: what the
    // rows below assert is gone was really there.
    for read in &reads {
        let listed = reported(&router, read, &doomed).await;
        assert_eq!(
            !listed.is_empty(),
            read.holds_a_record,
            "case {case:?}/{subject:?}: expected the directory to hold {expected} record before \
             the delete, got {listed:?}",
            subject = read.case,
            expected = if read.holds_a_record { "a" } else { "no" }
        );
    }

    // The delete is followed through to the end of the chain it owes, so every read below is
    // taken once the account holds no directory under the id.
    delete_directory_and_wait(&router, &doomed, case).await;

    for read in &reads {
        // The deleted id and the ids this account was never issued are answered the SAME way:
        // the modelled not-found refusal, naming the value the request sent.
        for id in std::iter::once(doomed.as_str()).chain(NEVER_ISSUED) {
            let (status, parsed) = call(&router, read.operation, request(read, id)).await;
            assert_eq!(
                status,
                400,
                "case {case:?}/{subject:?}: expected {operation} to refuse {id}, got {status} \
                 with {parsed}",
                subject = read.case,
                operation = read.operation
            );
            let reported_type = parsed["__type"].as_str().unwrap_or_default().to_string();
            assert!(
                reported_type.contains("DoesNotExist"),
                "case {case:?}/{subject:?}: expected the modelled not-found refusal for {id} \
                 from {operation}, got {parsed}",
                subject = read.case,
                operation = read.operation
            );
            assert!(
                string(&parsed, "Message", read.case).contains(id),
                "case {case:?}/{subject:?}: expected the refusal to name the id the request sent, \
                 got {parsed}",
                subject = read.case
            );
        }
    }

    // A call that ACTS on the directory is refused for the same dead id, with this service's
    // sentence for an id that resolves to no directory and the refusal's own request id: the
    // account holds no directory under it, so there is nothing to act on.
    for (operation, body) in [
        ("DeleteDirectory", json!({ "DirectoryId": &doomed })),
        ("GetSnapshotLimits", json!({ "DirectoryId": &doomed })),
        (
            "CreateSnapshot",
            json!({ "DirectoryId": &doomed, "Name": "after-the-delete" }),
        ),
    ] {
        refused_with(&router, operation, body, &does_not_exist(&doomed), case).await;
    }

    // The control directory went through none of it: it is still held, and its own listings
    // still answer, so the empty answers above are the deleted directory's.
    let still = reported(&router, &reads[0], &control).await;
    assert_eq!(
        still
            .first()
            .map(|described| string(described, "DirectoryId", "the control directory")),
        Some(control.clone()),
        "case \"the control directory\": expected the untouched directory to still be reported, \
         got {still:?}"
    );
}
