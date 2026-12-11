// SPDX-License-Identifier: CC0-1.0

//! WHICH request publishes the completion of a restore: the one that first reports the
//! temporary copy as being there.
//!
//! RULE under test: an operation that reports a change the CLOCK made due materialises that
//! change at THE instant it reports the store at — one request sees one instant — so a request
//! can never answer from a state in which the temporary copy a `RestoreObject` asked for has
//! arrived while the `s3:ObjectRestore:Completed` the clock owed for its arrival is still owed.
//! "Initiate a restore request, and then wait until a temporary copy of the object is
//! available" (`RestoreObject`'s own documentation): the copy arriving is the event a restore
//! pipeline waits on, and a consumer of that event is never left behind a caller that has
//! already been told — or served — the copy.
//!
//! The table spans what the rule generalises over: the OPERATION that reports the copy, which
//! is every operation whose answer depends on whether the retrieval has finished — the `HEAD`
//! that states it in `x-amz-restore`, the `GET` that refuses an archived object until there IS
//! a copy and then serves it, and the `RestoreObject` that restates a retrieval and so answers
//! "previously restored" once the copy is there — beside the archive class the version sits in
//! and the lifetime the copy is asked for.
//!
//! Every row drives real HTTP requests through the router of
//! [`super::object_event_notifications`], with the bus inbox a rule scoped to the completion's
//! detail-type targets. The ordering is what is asserted: a row polls its own operation until
//! that operation reports the copy, and then reads the inbox WITHOUT making another S3 request,
//! so the only request that could have published the event is the one that reported the copy.
//! Nothing waits for a fixed span: the copy is waited for by asking the operation under test,
//! inside a deadline well past any span this emulator records.

use std::time::Instant;

use serde_json::Value;
use service_com_amazonaws_s3_amazons3::state::ARCHIVED_STORAGE_CLASSES;

use super::object_event_notifications::{request_key, Answer, Emulator};
use super::object_tagging_event_sub_types::rule_on_detail_type;
use super::restore_and_retention_event_bus_details::{
    enable_event_bridge, envelope_of, restore_payload, COPY_BUDGET, POLL_INTERVAL,
    RESTORE_COMPLETED,
};

/// The operation a row reports the arrival of the copy through.
#[derive(Clone, Copy, Debug)]
enum Report {
    /// `HEAD /<bucket>/<key>` — "if an archive copy is already restored, the header value
    /// indicates when Amazon S3 is scheduled to delete the object copy"
    /// (`HeadObjectOutput$Restore`), so the copy is there once `x-amz-restore` stops saying the
    /// request is ongoing.
    Head,
    /// `GET /<bucket>/<key>` — "before you can retrieve the object you must first restore a
    /// copy using RestoreObject. Otherwise, this operation returns an InvalidObjectState error"
    /// (`GetObject`'s documentation of that error), so the copy is there once the read is served
    /// rather than refused.
    Get,
    /// `POST /<bucket>/<key>?restore` restating the retrieval — "if the object is previously
    /// restored, Amazon S3 returns 200 OK in the response" against the 202 of a retrieval it
    /// initiates (`RestoreObject`'s own documentation of its responses), so the copy is there
    /// once the restatement is answered 200.
    Restate,
}

/// One row: the operation the arrival of the copy is reported through, the archive class the
/// version is written in, the lifetime the copy is asked for and the key it is written at.
struct Row {
    case: &'static str,
    report: Report,
    /// One of [`ARCHIVED_STORAGE_CLASSES`] — the classes a restore acts on at all.
    storage_class: &'static str,
    /// "Lifetime of the active copy in days" (`RestoreRequest$Days`).
    days: i32,
    key: &'static str,
}

/// The table: one row per operation that reports the copy, across both archive classes, three
/// lifetimes and keys of three forms.
const ROWS: &[Row] = &[
    Row {
        case: "a HEAD that states the copy is there",
        report: Report::Head,
        storage_class: ARCHIVED_STORAGE_CLASSES[0],
        days: 1,
        key: "archive/ledger.bin",
    },
    Row {
        case: "a GET that serves the copy it was refused before",
        report: Report::Get,
        storage_class: ARCHIVED_STORAGE_CLASSES[1],
        days: 7,
        key: "quarter one/ledger copy.bin",
    },
    Row {
        case: "a restore restated once the copy is there",
        report: Report::Restate,
        storage_class: ARCHIVED_STORAGE_CLASSES[0],
        days: 30,
        key: "cold.bin",
    },
];

/// The bytes every row's archived version holds.
const PAYLOAD: &[u8] = b"archived payload";

/// What one look at the row's operation reported, and whether it reported the copy as being
/// there.
struct Look {
    answer: Answer,
    copy_is_there: bool,
}

/// Ask the row's operation once, reporting what it answered and whether that answer states the
/// temporary copy has arrived.
async fn look(emulator: &Emulator, row: &Row, bucket: &str) -> Look {
    let path = format!("/{bucket}/{}", request_key(row.key));
    match row.report {
        Report::Head => {
            let answer = emulator.send("s3", "HEAD", &path, &[], Vec::new()).await;
            let reported = answer.header("x-amz-restore").unwrap_or_default();
            let copy_is_there = reported.contains("ongoing-request=\"false\"");
            Look {
                answer,
                copy_is_there,
            }
        }
        Report::Get => {
            let answer = emulator.send("s3", "GET", &path, &[], Vec::new()).await;
            let copy_is_there = answer.status == 200;
            Look {
                answer,
                copy_is_there,
            }
        }
        Report::Restate => {
            let answer = emulator
                .s3_xml(
                    "POST",
                    &format!("{path}?restore"),
                    &restore_payload(row.days, None),
                )
                .await;
            let copy_is_there = answer.status == 200;
            Look {
                answer,
                copy_is_there,
            }
        }
    }
}

/// The status a look that does NOT report the copy yet must answer with: the retrieval is still
/// running, and each operation says so in its own way — a `HEAD` describes the object and
/// states the restore as ongoing, a `GET` is refused because there is no copy to serve
/// ("`InvalidObjectState`", 403), and a restatement of a running retrieval is refused as
/// `RestoreAlreadyInProgress` (409).
fn status_while_running(report: Report) -> u16 {
    match report {
        Report::Head => 200,
        Report::Get => 403,
        Report::Restate => 409,
    }
}

/// Poll the row's operation until it reports the copy as being there, or [`COPY_BUDGET`] has
/// passed — a DEADLINE on the loop and not a span the behaviour depends on, so a loaded host
/// only looks more often. Answers that operation's own answer, the one that reported the copy.
async fn reported_copy(emulator: &Emulator, row: &Row, bucket: &str) -> Answer {
    let case = row.case;
    let deadline = Instant::now() + COPY_BUDGET;
    loop {
        let look = look(emulator, row, bucket).await;
        if look.copy_is_there {
            return look.answer;
        }
        assert_eq!(
            look.answer.status,
            status_while_running(row.report),
            "case {case:?}: while the retrieval runs, {:?} must answer {}, got {} with {}",
            row.report,
            status_while_running(row.report),
            look.answer.status,
            look.answer.text()
        );
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {:?} never reported the temporary copy as being there",
            row.report
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: the request that first reports the temporary copy of a restore is the request that
/// publishes the completion the clock owed for it — for every operation that reports it.
#[tokio::test]
async fn the_request_that_reports_the_copy_publishes_the_completion() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let bucket = format!("restore-completion-bucket-{index}");
        let queue = format!("restore-completion-queue-{index}");
        emulator.create_bucket(&bucket).await;
        let queue_url = emulator.create_queue(&queue).await;
        rule_on_detail_type(
            &emulator,
            &format!("restore-completion-rule-{index}"),
            &bucket,
            RESTORE_COMPLETED,
            &queue,
        )
        .await;
        enable_event_bridge(&emulator, &bucket).await;

        // The archived version the restore acts on: the class is named on the write, and
        // "Amazon S3 returns this header for all objects except for S3 Standard storage class
        // objects" (`HeadObjectOutput$StorageClass`).
        let written = emulator
            .send(
                "s3",
                "PUT",
                &format!("/{bucket}/{}", request_key(row.key)),
                &[("x-amz-storage-class", row.storage_class)],
                PAYLOAD.to_vec(),
            )
            .await;
        assert_eq!(
            written.status,
            200,
            "case {case:?}: writing the archived version must succeed, got {} with {}",
            written.status,
            written.text()
        );

        // "If the object is not previously restored, then Amazon S3 returns 202 Accepted in the
        // response" (`RestoreObject`'s documentation of its responses).
        let initiated = emulator
            .s3_xml(
                "POST",
                &format!("/{bucket}/{}?restore", request_key(row.key)),
                &restore_payload(row.days, None),
            )
            .await;
        assert_eq!(
            initiated.status,
            202,
            "case {case:?}: initiating the restore must answer 202, got {} with {}",
            initiated.status,
            initiated.text()
        );

        // The one request that reported the copy. Nothing else reaches S3 from here on, so the
        // completion the inbox receives below can only have been published by this one.
        let reporting = reported_copy(&emulator, row, &bucket).await;
        if matches!(row.report, Report::Get) {
            assert_eq!(
                reporting.bytes(),
                PAYLOAD,
                "case {case:?}: the served copy must carry the archived bytes, got {:?}",
                reporting.text()
            );
        }

        let envelope = envelope_of(&emulator, &queue_url, case, RESTORE_COMPLETED).await;
        let detail = &envelope["detail"];
        assert_eq!(
            detail["bucket"]["name"].as_str(),
            Some(bucket.as_str()),
            "case {case:?}: expected detail.bucket.name {bucket:?}, got {envelope}"
        );
        assert_eq!(
            detail["object"]["key"].as_str(),
            Some(row.key),
            "case {case:?}: expected detail.object.key {:?}, got {envelope}",
            row.key
        );
        assert_eq!(
            detail["source-storage-class"].as_str(),
            Some(row.storage_class),
            "case {case:?}: the completion must name the class it was restored from, got \
             {envelope}"
        );
        // There IS a copy now, so the completion states when it goes away.
        assert!(
            matches!(detail["restore-expiry-time"], Value::String(_)),
            "case {case:?}: the completion must state when the copy expires, got {envelope}"
        );
    }
}
