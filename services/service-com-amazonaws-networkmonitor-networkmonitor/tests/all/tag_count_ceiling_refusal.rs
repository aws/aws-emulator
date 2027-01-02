// SPDX-License-Identifier: CC0-1.0

//! How the tagging writes STATE the refusal of a call that would leave a
//! resource carrying more tags of a caller's own than AWS's per-resource
//! user-tag ceiling.
//!
//! Every case drives real HTTP through the router, so what is asserted is the
//! wire behaviour a `networkmonitor` SDK client sees. The harness
//! (`router`/`call`/…) is the one `monitor_and_probe` owns, and the tagging
//! requests are the ones `resource_tags` owns.
//!
//! THE RULE: the tag set a call leaves a resource carrying may hold at most 50
//! tags of the caller's own, so a call whose RESULTANT set is past that is
//! refused with HTTP 400 `ValidationException` stating the whole sentence AWS's
//! tagging layer answers for the limit, and stores nothing — whichever operation
//! assigned the tags and whichever resource kind carries them. A call whose
//! resultant set is at or under the ceiling is accepted, so the rule is about
//! the ceiling and not about refusing.
//!
//! WHERE the count is judged decides which refusal answers: a REQUEST carrying
//! more pairs than the modelled `TagMap` admits breaks a modelled constraint on
//! the body, which this service refuses at its front door
//! (`BadRequestException`, see `monitor_lifecycle_and_front_door`), while the
//! RESULTANT set is a rule only the handler can apply and therefore the one it
//! states itself. The last case pins that split.
//!
//! The table spans the class the rule covers: which operation assigns the tags
//! (`CreateMonitor`'s `tags` and an inline probe's `probeTags`, `TagResource`'s
//! merge), how far past the ceiling the resultant set lands (one pair, two,
//! many), which resource kind the model's `resourceArn` references (a monitor
//! and a probe), and whether the request mixes keys the resource already carries
//! with new ones.

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::monitor_and_probe::{
    create_monitor, error_code, error_message, get_monitor, router, source_arn, ACCOUNT,
};
use super::resource_tags::{
    fixture, list_tags, tag_resource, user_tags_message, Target, MAX_TAGS, MAX_USER_TAGS,
    TAG_LIMIT_CODE, TAG_MUTATION_STATUS,
};

/// The error code this service's front door names for a request BODY that
/// breaks a modelled constraint, and the one sentence it states — the behaviour
/// `monitor_lifecycle_and_front_door` pins for every modelled constraint on a
/// body value.
const FRONT_DOOR_CODE: &str = "BadRequestException";
const INVALID_REQUEST_BODY: &str = "Invalid request body";

/// `count` distinct pairs whose keys are the ones a fixture's stored tags use,
/// so a request built from this map OVERWRITES rather than adds.
fn stored_keys(count: usize) -> Vec<String> {
    (0..count).map(|index| format!("key-{index:03}")).collect()
}

/// `count` pairs no fixture stores, so each one a request names is a key the
/// resource does not carry yet.
fn new_pairs(count: usize) -> Value {
    let mut map = Map::new();
    for index in 0..count {
        map.insert(format!("new-{index:03}"), json!("v"));
    }
    Value::Object(map)
}

/// A JSON map of `count` stored pairs — what a fixture is created carrying.
fn stored_pairs(count: usize) -> Value {
    let mut map = Map::new();
    for key in stored_keys(count) {
        map.insert(key, json!("v"));
    }
    Value::Object(map)
}

/// One row: what it exercises, how many pairs the target already carries, which
/// resource kind the call addresses, and the pairs it writes.
struct Case {
    case: &'static str,
    stored: usize,
    target: Target,
    written: Value,
}

/// Create a fixture whose addressed resource carries `stored` pairs, and answer
/// the ARN of the resource the row addresses beside the tags it carries.
async fn fixture_for(
    router: &MultiServiceRouter,
    name: &str,
    stored: usize,
    target: Target,
) -> (String, Value) {
    let carried = stored_pairs(stored);
    let (monitor_arn, probe_arn) = match target {
        Target::Monitor => fixture(router, name, &carried, &json!({"role": "edge"})).await,
        Target::Probe => fixture(router, name, &json!({"team": "net"}), &carried).await,
    };
    let arn = match target {
        Target::Monitor => monitor_arn,
        Target::Probe => probe_arn,
    };
    (arn, carried)
}

/// The tags `ListTagsForResource` reports for one ARN.
async fn stored_tags(router: &MultiServiceRouter, resource_arn: &str) -> Value {
    let (status, listed) = list_tags(router, resource_arn).await;
    assert_eq!(
        status, 200,
        "expected ListTagsForResource 200 for {resource_arn}, got {status} {listed:?}"
    );
    listed.get("tags").cloned().unwrap_or(Value::Null)
}

/// How many pairs `ListTagsForResource` reports for one ARN.
async fn stored_count(router: &MultiServiceRouter, resource_arn: &str) -> usize {
    stored_tags(router, resource_arn)
        .await
        .as_object()
        .map_or(0, Map::len)
}

/// A write whose resultant set would pass the ceiling is refused with the
/// sentence for the limit — and stores nothing.
#[tokio::test]
async fn a_write_past_the_tag_map_maximum_is_stated_as_the_bound_it_broke() {
    // Each row's merged count is `stored` plus the keys it names that the
    // resource does not carry yet.
    let cases: Vec<Case> = vec![
        Case {
            case: "the reported case: at the ceiling on a monitor, one new key",
            stored: MAX_USER_TAGS,
            target: Target::Monitor,
            written: new_pairs(1),
        },
        Case {
            case: "at the ceiling on a probe, one new key",
            stored: MAX_USER_TAGS,
            target: Target::Probe,
            written: new_pairs(1),
        },
        Case {
            case: "one under the ceiling, two new keys",
            stored: MAX_USER_TAGS - 1,
            target: Target::Monitor,
            written: new_pairs(2),
        },
        Case {
            case: "well under the ceiling, a request of many new keys",
            stored: MAX_USER_TAGS - 10,
            target: Target::Probe,
            written: new_pairs(15),
        },
        Case {
            case: "two under the ceiling, three new keys beside one already stored",
            stored: MAX_USER_TAGS - 2,
            target: Target::Monitor,
            written: {
                let mut map = new_pairs(3);
                if let Value::Object(pairs) = &mut map {
                    pairs.insert(stored_keys(1)[0].clone(), json!("overwritten"));
                }
                map
            },
        },
        Case {
            case: "half the ceiling stored, a request of half the ceiling again",
            stored: MAX_USER_TAGS / 2 + 1,
            target: Target::Probe,
            written: new_pairs(MAX_USER_TAGS / 2),
        },
    ];

    let router = router();
    for (index, row) in cases.iter().enumerate() {
        let case = row.case;
        let (arn, carried) =
            fixture_for(&router, &format!("tag-ceiling-{index}"), row.stored, row.target).await;
        let requested = row
            .written
            .as_object()
            .expect("a row writes a tag map")
            .clone();
        let already = carried.as_object().expect("a fixture stores a tag map");
        let merged = row.stored
            + requested
                .keys()
                .filter(|key| !already.contains_key(*key))
                .count();
        assert!(
            merged > MAX_USER_TAGS,
            "case {case:?}: the row must land past the ceiling, got a merged count of {merged}"
        );

        let (status, refused) = tag_resource(&router, &arn, &row.written).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            TAG_LIMIT_CODE,
            "case {case:?}: expected {TAG_LIMIT_CODE}, got {refused:?}"
        );
        let expected = user_tags_message();
        let message = error_message(&refused);
        assert_eq!(
            message, expected,
            "case {case:?}: expected message {expected:?}, got {message:?}"
        );
        assert!(
            !message.contains('"'),
            "case {case:?}: a refusal must carry no Rust Debug quoting, got {message:?}"
        );
        // A refused write stores none of the pairs it carried: the resource is
        // left with exactly the tags it was created with.
        let listed = stored_tags(&router, &arn).await;
        assert_eq!(
            listed, carried,
            "case {case:?}: the refused write must persist nothing, got {listed:?}"
        );
    }
}

/// A write whose RESULTANT set lands at or under the ceiling is accepted,
/// whatever the request's own size: the ceiling is on what the resource is left
/// carrying.
///
/// The rows differ along how the merge stays inside the ceiling — overwriting
/// keys already stored at the ceiling, filling the last free slot, overwriting
/// many keys at once, and a request that fills an empty resource to exactly the
/// ceiling.
#[tokio::test]
async fn a_write_whose_merged_set_is_within_the_maximum_is_stored() {
    // (case, pairs already stored, the resource kind, the pairs written, the
    // count the resource is left carrying)
    let cases: Vec<(&str, usize, Target, Value, usize)> = vec![
        (
            "at the ceiling, overwriting one key already stored",
            MAX_USER_TAGS,
            Target::Monitor,
            {
                let mut map = Map::new();
                map.insert(stored_keys(1)[0].clone(), json!("overwritten"));
                Value::Object(map)
            },
            MAX_USER_TAGS,
        ),
        (
            "at the ceiling on a probe, overwriting ten keys already stored",
            MAX_USER_TAGS,
            Target::Probe,
            {
                let mut map = Map::new();
                for key in stored_keys(10) {
                    map.insert(key, json!("overwritten"));
                }
                Value::Object(map)
            },
            MAX_USER_TAGS,
        ),
        (
            "one under the ceiling, one new key fills the last slot",
            MAX_USER_TAGS - 1,
            Target::Monitor,
            new_pairs(1),
            MAX_USER_TAGS,
        ),
        (
            "one under the ceiling, one new key beside an overwrite",
            MAX_USER_TAGS - 1,
            Target::Probe,
            {
                let mut map = new_pairs(1);
                if let Value::Object(pairs) = &mut map {
                    pairs.insert(stored_keys(1)[0].clone(), json!("overwritten"));
                }
                map
            },
            MAX_USER_TAGS,
        ),
        (
            "nothing stored, a request of exactly the ceiling",
            0,
            Target::Monitor,
            new_pairs(MAX_USER_TAGS),
            MAX_USER_TAGS,
        ),
    ];

    let router = router();
    for (index, (case, stored, target, written, want_count)) in cases.iter().enumerate() {
        let (arn, _) = fixture_for(
            &router,
            &format!("tag-within-{index}"),
            *stored,
            *target,
        )
        .await;
        let (status, body) = tag_resource(&router, &arn, written).await;
        assert_eq!(
            status, TAG_MUTATION_STATUS,
            "case {case:?}: expected TagResource {TAG_MUTATION_STATUS}, got {status} {body:?}"
        );
        let held = stored_count(&router, &arn).await;
        assert_eq!(
            held, *want_count,
            "case {case:?}: expected the resource to be left carrying {want_count} pairs, got \
             {held}"
        );
        // The pairs the call named are what a later read reports.
        let listed = stored_tags(&router, &arn).await;
        for (key, value) in written.as_object().expect("a row writes a tag map") {
            assert_eq!(
                listed.get(key),
                Some(value),
                "case {case:?}: expected the stored tags to carry {key:?}={value:?}, got \
                 {listed:?}"
            );
        }
    }
}

/// A CREATE is held to the same ceiling as a later write: the tag set it would
/// leave on each resource it stores — the monitor's `tags` and each inline
/// probe's `probeTags` — is judged before anything is written, so a create past
/// the ceiling is refused with the sentence for the limit and stores no monitor
/// at all, which is what a later read of that name answers.
///
/// The rows span the class: which map carries the tags (the monitor's, an inline
/// probe's), where the count lands (well under, exactly at the ceiling, one
/// past, far past, up to the modelled `TagMap` maximum the front door admits),
/// and a create whose two maps are each at the ceiling — two resources, two
/// ceilings, so their sum is not judged against one.
#[tokio::test]
async fn a_create_past_the_user_tag_ceiling_stores_nothing() {
    // (case, the monitor's `tags` count, the inline probe's `probeTags` count
    //  (`None` for a create with no probe), whether the create is refused)
    let cases: Vec<(&str, usize, Option<usize>, bool)> = vec![
        ("no tags at all", 0, None, false),
        ("a handful of tags", 3, None, false),
        ("exactly the ceiling on the monitor", MAX_USER_TAGS, None, false),
        (
            "the reported case: one past the ceiling on the monitor",
            MAX_USER_TAGS + 1,
            None,
            true,
        ),
        (
            "far past the ceiling: the modelled TagMap maximum the front door admits",
            MAX_TAGS,
            None,
            true,
        ),
        (
            "each map at the ceiling: two resources, two ceilings",
            MAX_USER_TAGS,
            Some(MAX_USER_TAGS),
            false,
        ),
        (
            "the monitor inside the ceiling, an inline probe one past it",
            1,
            Some(MAX_USER_TAGS + 1),
            true,
        ),
    ];

    let router = router();
    for (index, (case, monitor_tags, probe_tags, refused)) in cases.iter().enumerate() {
        let name = format!("create-ceiling-{index}");
        let probe = probe_tags.map(|count| {
            format!(
                r#","probes":[{{"sourceArn":"{}","destination":"10.0.0.1","protocol":"ICMP","packetSize":56,"probeTags":{}}}]"#,
                source_arn(),
                new_pairs(count)
            )
        });
        let body = format!(
            r#"{{"monitorName":"{name}","tags":{}{}}}"#,
            new_pairs(*monitor_tags),
            probe.unwrap_or_default()
        );
        let (status, created) = create_monitor(&router, &body).await;

        if !refused {
            assert_eq!(
                status, 200,
                "case {case:?}: expected CreateMonitor 200, got {status} {created:?}"
            );
            let (status, got) = get_monitor(&router, &name).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected GetMonitor 200, got {status} {got:?}"
            );
            assert_eq!(
                got.get("tags"),
                Some(&new_pairs(*monitor_tags)),
                "case {case:?}: expected the monitor to carry the tags the create assigned, got \
                 {got:?}"
            );
            continue;
        }

        assert_eq!(
            status, 400,
            "case {case:?}: expected CreateMonitor HTTP 400, got {status} {created:?}"
        );
        assert_eq!(
            error_code(&created),
            TAG_LIMIT_CODE,
            "case {case:?}: expected {TAG_LIMIT_CODE}, got {created:?}"
        );
        let message = error_message(&created);
        assert_eq!(
            message,
            user_tags_message(),
            "case {case:?}: expected the sentence AWS states for the user-tag ceiling, got \
             {message:?}"
        );
        // A refused create stores nothing, so the name it asked for resolves to
        // no monitor: the read answers the not-found sentence rather than a
        // monitor AWS would never have created.
        let (status, missing) = get_monitor(&router, &name).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected GetMonitor 404 after the refused create, got {status} \
             {missing:?}"
        );
        assert_eq!(
            error_code(&missing),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {missing:?}"
        );
        let expected =
            format!("No existing monitor found for account {ACCOUNT} and monitorName {name}.");
        let read_message = error_message(&missing);
        assert_eq!(
            read_message, expected,
            "case {case:?}: expected {expected:?}, got {read_message:?}"
        );
    }
}

/// WHERE the count is judged decides which refusal answers: the REQUEST's own
/// map is a modelled constraint on the body, which this service refuses at its
/// front door, while the RESULTANT set is the handler's own rule, stated as the
/// sentence for the limit.
#[tokio::test]
async fn the_request_is_judged_at_the_front_door_and_the_merge_by_the_handler() {
    let router = router();

    // The body breaks the modelled `TagMap` maximum, so the front door answers
    // and the handler never runs.
    let (front_door_arn, _) = fixture_for(&router, "tag-bound-body", 0, Target::Monitor).await;
    let (status, refused) = tag_resource(&router, &front_door_arn, &new_pairs(MAX_TAGS + 1)).await;
    assert_eq!(
        status, 400,
        "expected the body refusal to be HTTP 400, got {status} {refused:?}"
    );
    assert_eq!(
        error_code(&refused),
        FRONT_DOOR_CODE,
        "expected the body past the modelled maximum to be a front-door rejection, got \
         {refused:?}"
    );
    assert_eq!(
        error_message(&refused),
        INVALID_REQUEST_BODY,
        "expected the front door's own sentence, got {refused:?}"
    );
    // Nothing was stored by the refused call.
    assert_eq!(
        stored_count(&router, &front_door_arn).await,
        0,
        "expected the refused body to store nothing"
    );

    // The request here is one pair, well inside the modelled maximum; the set
    // the merge would store is not, which is the handler's rule to state.
    let (merged_arn, _) =
        fixture_for(&router, "tag-bound-merge", MAX_USER_TAGS, Target::Monitor).await;
    let (status, authored) = tag_resource(&router, &merged_arn, &new_pairs(1)).await;
    assert_eq!(
        status, 400,
        "expected the merged refusal to be HTTP 400, got {status} {authored:?}"
    );
    assert_eq!(
        error_code(&authored),
        TAG_LIMIT_CODE,
        "expected the tagging front end's own code, got {authored:?}"
    );
    let message = error_message(&authored);
    assert_eq!(
        message,
        user_tags_message(),
        "expected the sentence AWS states for the user-tag ceiling, got {message:?}"
    );
}
