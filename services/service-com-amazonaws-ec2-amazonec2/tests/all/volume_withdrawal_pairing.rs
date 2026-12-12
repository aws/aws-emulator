// SPDX-License-Identifier: CC0-1.0

//! Pairing the two halves of ONE volume create whose key refused it, with several such
//! creates in flight at once.
//!
//! THE RULE: the outcome of a volume create that cannot produce its volume is published as a
//! `createVolume` / `failed` EBS Volume Notification naming in the envelope's `resources` the
//! volume AND the encryption key that decided the outcome, and the volume the call was
//! answered with is then taken back, published as that SAME call's `deleteVolume` /
//! `deleted` outcome under the create's own `request-id` and naming the volume alone; a create
//! that produces its volume publishes its outcome once, naming the volume alone, and is never
//! withdrawn. So the two halves of one create are paired by the id of the call they belong
//! to, per call — not per key, per volume state or per order of arrival.
//!
//! [`crate::volume_create_notifications`] and [`crate::volume_create_failure_withdrawal`] pin
//! that rule one create at a time, each row drained before the next create is made. The rows
//! here span what is left: SEVERAL creates settling CONCURRENTLY, so the pairing is read off
//! events that interleave, and two failures under the SAME key, so a pair cannot be matched by
//! the key or the state that caused it. They differ along what decides the outcome — a
//! disabled key (twice, two different volumes), a key scheduled for deletion, a reference no
//! key of the account carries, and a key that serves — and all of them are issued before any
//! event is read.
//!
//! The wiring, the queue and the event helpers are
//! [`crate::volume_create_notifications`]'s: AWS KMS, EventBridge and Amazon SQS are mounted
//! beside Amazon EC2 on one engine, every key is minted and moved through KMS's own API, and
//! every event is read off the queue a real rule on the real default bus delivered it to.

use serde_json::{json, Value};

use super::ec2_query::{call, error_code, error_message};
use super::volume_create_notifications::{
    create_volume, delivered_for, drain, emulator, key, kms_ok, names_volume, only_event, p,
    watched_queue, AVAILABLE, CREATE_VOLUME_EVENT, DELETED, DELETE_VOLUME_EVENT, FAILED,
    POLL_INTERVAL, REGION,
};

/// The error code `DescribeVolumes` answers for an id the account holds no volume for —
/// spelled out here rather than imported, so a wrong constant in the implementation cannot
/// make this suite pass.
const VOLUME_NOT_FOUND: &str = "InvalidVolume.NotFound";

/// How many further drains the control row makes while asserting that nothing more is
/// published about a volume that WAS created, so a late withdrawal still fails the row.
const HELD_READS: usize = 4;

/// One create made before any event is read, and what the events about it must say.
struct Row {
    case: &'static str,
    /// The key identifier the create names.
    key_id: String,
    /// How that key's owner names it, which a failed outcome carries beside the volume — and
    /// `None` where no key of the account is named at all, there being none to implicate.
    key_arn: Option<String>,
    /// Whether the key refuses the volume's data key, and so whether the outcome is `failed`
    /// and the volume is taken back.
    refused: bool,
    /// The sentence the outcome must carry, and the empty string for one that did not fail;
    /// `None` where the row does not pin the refusing service's wording.
    cause: Option<String>,
}

/// The resources an envelope names, in the order it names them.
fn resources(event: &Value) -> Vec<String> {
    event["resources"]
        .as_array()
        .map(|resources| {
            resources
                .iter()
                .map(|resource| resource.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// THE RULE over several creates settling at once.
#[tokio::test]
async fn each_withdrawal_carries_its_own_create_request_id() {
    let setup = "the volume notification wiring";
    let router = emulator();
    let url = watched_queue(&router, setup, "ebs-volume-withdrawal-pairs").await;

    // Every key is minted by AWS KMS itself and moved into the state its rows are about
    // through KMS's own API.
    let (disabled, disabled_arn) = key(&router, "a disabled key").await;
    kms_ok(
        &router,
        "a disabled key",
        "DisableKey",
        json!({ "KeyId": &disabled }),
    )
    .await;
    let (pending, pending_arn) = key(&router, "a key pending deletion").await;
    kms_ok(
        &router,
        "a key pending deletion",
        "ScheduleKeyDeletion",
        json!({ "KeyId": &pending, "PendingWindowInDays": 7 }),
    )
    .await;
    let (serving, _) = key(&router, "a serving key").await;

    let rows = vec![
        Row {
            case: "the first volume under a disabled key",
            key_id: disabled.clone(),
            key_arn: Some(disabled_arn.clone()),
            refused: true,
            // The sentence KMS states about a key in that state: what names the key and what
            // about it refused the data key.
            cause: Some(format!("{disabled_arn} is disabled.")),
        },
        Row {
            case: "a second volume under that same disabled key",
            key_id: disabled.clone(),
            key_arn: Some(disabled_arn.clone()),
            refused: true,
            cause: Some(format!("{disabled_arn} is disabled.")),
        },
        Row {
            case: "a volume under a key scheduled for deletion",
            key_id: pending.clone(),
            key_arn: Some(pending_arn.clone()),
            refused: true,
            cause: Some(format!("{pending_arn} is pending deletion.")),
        },
        Row {
            case: "a volume under a reference no key of the account carries",
            key_id: "11111111-2222-3333-4444-555555555555".to_string(),
            key_arn: None,
            refused: true,
            cause: None,
        },
        Row {
            case: "a volume under a key that serves",
            key_id: serving.clone(),
            key_arn: None,
            refused: false,
            cause: Some(String::new()),
        },
    ];

    // EVERY create is made first, so the outcomes settle together and the events of one
    // create interleave with another's.
    let mut created: Vec<(String, String)> = Vec::new();
    for row in &rows {
        let (volume_id, volume_arn) = create_volume(
            &router,
            row.case,
            vec![p("Encrypted", "true"), p("KmsKeyId", row.key_id.clone())],
        )
        .await;
        created.push((volume_id, volume_arn));
    }

    // Every envelope drained while one row's own events were being waited for, so nothing
    // another row published is lost to this row's poll.
    let mut spare: Vec<Value> = Vec::new();
    // The id each create's own outcome reported: the ids tell two calls apart, so no two
    // creates may report the same one — not even two under the same key.
    let mut request_ids: Vec<String> = Vec::new();
    for (row, (volume_id, volume_arn)) in rows.iter().zip(&created) {
        let case = row.case;
        let want = if row.refused { 2 } else { 1 };
        let delivered = delivered_for(&router, case, &url, volume_arn, want, &mut spare).await;
        assert_eq!(
            delivered.len(),
            want,
            "case {case:?}: exactly {want} notification(s) are published for {volume_id}, got \
             {delivered:?}"
        );

        let outcome = only_event(case, &delivered, CREATE_VOLUME_EVENT);
        let expected_result = if row.refused { FAILED } else { AVAILABLE };
        assert_eq!(
            outcome["detail"]["result"].as_str(),
            Some(expected_result),
            "case {case:?}: expected the result {expected_result}, got {outcome}"
        );
        let reported_cause = outcome["detail"]["cause"].as_str().unwrap_or_else(|| {
            panic!("case {case:?}: the detail carries a cause member, got {outcome}")
        });
        match &row.cause {
            Some(expected) => assert_eq!(
                reported_cause, expected,
                "case {case:?}: expected the cause {expected:?}, got {reported_cause:?}"
            ),
            None => assert!(
                !reported_cause.is_empty(),
                "case {case:?}: a failed outcome states why, got {reported_cause:?}"
            ),
        }
        // The resources the outcome IMPLICATES: the volume, then the key that decided it
        // where one is named at all.
        let mut expected_resources = vec![volume_arn.clone()];
        expected_resources.extend(row.key_arn.clone());
        assert_eq!(
            resources(outcome),
            expected_resources,
            "case {case:?}: expected the resources {expected_resources:?}, got {outcome}"
        );

        let request_id = outcome["detail"]["request-id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the outcome names its call, got {outcome}"))
            .to_string();
        assert!(
            !request_ids.contains(&request_id),
            "case {case:?}: {request_id:?} was already reported for another create, got \
             {request_ids:?}"
        );
        request_ids.push(request_id.clone());

        if row.refused {
            // THE PAIRING: the withdrawal belongs to THIS create, whichever key refused it
            // and whichever other creates settled beside it.
            let withdrawal = only_event(case, &delivered, DELETE_VOLUME_EVENT);
            assert_eq!(
                withdrawal["detail"]["result"].as_str(),
                Some(DELETED),
                "case {case:?}: expected the result {DELETED}, got {withdrawal}"
            );
            assert_eq!(
                withdrawal["detail"]["cause"].as_str(),
                Some(""),
                "case {case:?}: the withdrawal itself failed at nothing, got {withdrawal}"
            );
            assert_eq!(
                withdrawal["detail"]["request-id"].as_str(),
                Some(request_id.as_str()),
                "case {case:?}: the withdrawal is what became of the create {request_id:?}, got \
                 {withdrawal}"
            );
            assert_eq!(
                resources(withdrawal),
                vec![volume_arn.clone()],
                "case {case:?}: the withdrawal names the one volume that left, got {withdrawal}"
            );

            // AND THE VOLUME IS GONE: the account's own view of that id agrees with the
            // withdrawal the events reported.
            let (status, body) = call(
                &router,
                REGION,
                "DescribeVolumes",
                &[p("VolumeId.1", volume_id.clone())],
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case:?}: a withdrawn volume is refused, got {status} with {body}"
            );
            assert_eq!(
                error_code(&body),
                VOLUME_NOT_FOUND,
                "case {case:?}: expected {VOLUME_NOT_FOUND}, got {body}"
            );
            assert_eq!(
                error_message(&body),
                format!("The volume '{volume_id}' does not exist."),
                "case {case:?}: expected the sentence naming {volume_id}, got {body}"
            );
        } else {
            // A volume that WAS created is never withdrawn, and the account still holds it.
            for read in 0..HELD_READS {
                for event in drain(&router, case, &url).await {
                    assert!(
                        !names_volume(&event, volume_arn),
                        "case {case:?}, read {read}: a volume that was created is never \
                         withdrawn, got {event}"
                    );
                    spare.push(event);
                }
                tokio::time::sleep(POLL_INTERVAL).await;
            }
            let (status, body) = call(
                &router,
                REGION,
                "DescribeVolumes",
                &[p("VolumeId.1", volume_id.clone())],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: {volume_id} is still held by the account, got {status} with \
                 {body}"
            );
        }
    }
}
