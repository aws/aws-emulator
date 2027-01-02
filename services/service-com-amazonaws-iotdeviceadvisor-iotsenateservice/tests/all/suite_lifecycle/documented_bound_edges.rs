// SPDX-License-Identifier: CC0-1.0

//! Which requests this service ACCEPTS and which it REFUSES at the edges of the constraints
//! its model publishes, driven over the wire.
//!
//! The rule under test, one level above the recorded cases:
//!
//! > A published `@length`, `@range` or `@pattern` on a request member of this service is
//! > not, on its own, a refusal: Device Advisor SERVES a request whose root-group document,
//! > idempotency token or page size lies outside the bound its shape declares, and one whose
//! > tag value lies below it; it refuses a request only by a rule the service itself applies
//! > — the ceilings a tag's key and value shapes publish, the per-resource tag quota, and a
//! > device under test naming a role Device Advisor cannot assume — each with that service's
//! > own message.
//!
//! So the rows differ along what the rule generalises over: WHICH member carries the value
//! (the configuration's root group, the create's client token, a tag's value, a tag's key,
//! either listing's page size), WHERE the value sits relative to the published bound (at it,
//! one inside, one past, far past, and — for the token — the endpoint characters of its
//! character class and a character outside it), and HOW the length is counted (ASCII and
//! multi-byte characters, so a bound in characters is not a bound in bytes). Each accepted
//! row is read BACK through `GetSuiteDefinition` and `ListTagsForResource`, so what the
//! service answered is what it stored.
//!
//! The device-role half of the rule needs IAM — the role is resolved against the account's
//! own IAM records — so it lives in [`super::device_role_resolution`] beside this suite, on
//! an emulator with IAM mounted.

use serde_json::{json, Value};

use super::{Answer, Emulator, ROLE_ARN};

/// The region every case below signs for.
const REGION: &str = "us-east-1";

/// The bounds the members below publish, written out from the MODEL rather than imported
/// from the crate, so a change to a crate constant fails here instead of moving the
/// expectation with it. Source:
/// `smithy_query(query="shape",shape="RootGroup,ClientToken,String256,String128,MaxResults")`.
const ROOT_GROUP_MAX: usize = 2048;
const CLIENT_TOKEN_MIN: usize = 1;
const CLIENT_TOKEN_MAX: usize = 64;
const TAG_VALUE_MAX: usize = 256;
const TAG_KEY_MIN: usize = 1;
const TAG_KEY_MAX: usize = 128;
const MAX_RESULTS_MIN: i64 = 1;
const MAX_RESULTS_MAX: i64 = 50;

/// The endpoint characters of `ClientToken`'s `^[\u0021-\u007E]+$` character class, which a
/// `@pattern` range includes both of.
const TOKEN_CLASS_FIRST: char = '\u{21}';
const TOKEN_CLASS_LAST: char = '\u{7E}';

/// One `CreateSuiteDefinition` request, as a client sends it.
async fn create(emulator: &Emulator, request: Value) -> Answer {
    emulator
        .call("POST", "/suiteDefinitions", REGION, Some(request))
        .await
}

/// A configuration naming `root_group`, with nothing else varied.
fn configuration(name: &str, root_group: &str) -> Value {
    json!({
        "suiteDefinitionName": name,
        "rootGroup": root_group,
        "devicePermissionRoleArn": ROLE_ARN,
    })
}

/// The stored `rootGroup` of the definition `id`, read back through `GetSuiteDefinition`.
async fn stored_root_group(emulator: &Emulator, case: &str, id: &str) -> String {
    let read = emulator
        .call("GET", &format!("/suiteDefinitions/{id}"), REGION, None)
        .await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: expected HTTP 200 from GetSuiteDefinition, got {} {}",
        read.status, read.body
    );
    read.member("suiteDefinitionConfiguration")["rootGroup"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no stored rootGroup in {}", read.body))
        .to_string()
}

/// RULE: a root-group document outside `RootGroup`'s published `len 0..2048` is accepted and
/// STORED, so a later read answers the document the caller sent.
///
/// The rows span the bound (one inside it, exactly at it, one past it, far past it) and how
/// the characters are counted (a document of multi-byte characters at the bound is twice as
/// many bytes and still at the bound).
#[tokio::test]
async fn a_root_group_outside_the_published_bound_is_served_and_stored() {
    let emulator = Emulator::new();

    // (case, the document sent)
    let rows: Vec<(String, String)> = vec![
        ("one character inside the maximum".to_string(), "g".repeat(ROOT_GROUP_MAX - 1)),
        ("exactly at the maximum".to_string(), "g".repeat(ROOT_GROUP_MAX)),
        ("one character past the maximum".to_string(), "g".repeat(ROOT_GROUP_MAX + 1)),
        ("far past the maximum".to_string(), "g".repeat(ROOT_GROUP_MAX * 4)),
        (
            "multi-byte characters at the maximum".to_string(),
            "é".repeat(ROOT_GROUP_MAX),
        ),
        (
            "multi-byte characters past the maximum".to_string(),
            "é".repeat(ROOT_GROUP_MAX + 1),
        ),
        (
            // A real root group is a document, and the one AWS probes the bound with is a
            // group whose name fills the member: a value past the bound is still stored as
            // the caller wrote it.
            "a document padded past the maximum".to_string(),
            format!(
                r#"{{"configuration":{{}},"tests":[{{"name":"{}","configuration":{{}}}}]}}"#,
                "c".repeat(ROOT_GROUP_MAX)
            ),
        ),
    ];

    for (index, (case, root_group)) in rows.into_iter().enumerate() {
        let created = create(
            &emulator,
            json!({
                "suiteDefinitionConfiguration":
                    configuration(&format!("root-group-{index}"), &root_group),
            }),
        )
        .await;
        assert_eq!(
            (created.status, created.error_code.as_deref()),
            (200, None),
            "case {case:?}: a root group of {} characters must be served, got {} {:?} {}",
            root_group.chars().count(),
            created.status,
            created.error_code,
            created.body
        );
        let id = created.string("suiteDefinitionId");
        let stored = stored_root_group(&emulator, &case, &id).await;
        assert_eq!(
            stored, root_group,
            "case {case:?}: the stored document must be the one sent, got {} characters",
            stored.chars().count()
        );
    }
}

/// RULE: a `clientToken` outside `ClientToken`'s published `len 1..64` or its
/// `^[\u0021-\u007E]+$` character class is accepted as the idempotency token of the call —
/// and it still IDENTIFIES the call, so sending it again answers the definition the first
/// call minted rather than a second one.
///
/// The rows span the length bound (both published ends, one past each) and the character
/// class (built from its two endpoint characters, and carrying a character on either side of
/// the range as well as a multi-byte one).
#[tokio::test]
async fn a_client_token_outside_the_published_class_is_served_and_still_identifies_the_call() {
    let emulator = Emulator::new();

    // (case, the token sent)
    let rows: Vec<(&str, String)> = vec![
        ("at the minimum length", "t".repeat(CLIENT_TOKEN_MIN)),
        (
            "at the maximum length, from the endpoint characters of the class",
            format!(
                "{TOKEN_CLASS_FIRST}{}{TOKEN_CLASS_LAST}",
                "a".repeat(CLIENT_TOKEN_MAX - 2)
            ),
        ),
        ("one character past the maximum", "t".repeat(CLIENT_TOKEN_MAX + 1)),
        ("far past the maximum", "t".repeat(CLIENT_TOKEN_MAX * 16)),
        ("a character below the class (a space)", "token one".to_string()),
        ("a character above the class (a delete)", "token\u{7F}one".to_string()),
        ("a multi-byte character outside the class", "token-é".to_string()),
    ];

    for (index, (case, token)) in rows.into_iter().enumerate() {
        let request = json!({
            "suiteDefinitionConfiguration": configuration(&format!("token-{index}"), "g"),
            "clientToken": token,
        });
        let created = create(&emulator, request.clone()).await;
        assert_eq!(
            (created.status, created.error_code.as_deref()),
            (200, None),
            "case {case:?}: a client token of {} characters must be served, got {} {:?} {}",
            token.chars().count(),
            created.status,
            created.error_code,
            created.body
        );

        // The token is an `@idempotencyToken`: the same request carrying it again is a
        // RETRY, whatever the token's characters.
        let retried = create(&emulator, request).await;
        assert_eq!(
            (retried.status, retried.error_code.as_deref()),
            (200, None),
            "case {case:?}: a retry must be served, got {} {:?} {}",
            retried.status,
            retried.error_code,
            retried.body
        );
        assert_eq!(
            retried.string("suiteDefinitionId"),
            created.string("suiteDefinitionId"),
            "case {case:?}: a retry must answer the definition the first call minted"
        );
    }
}

/// The tags of the definition `id`, read back through `ListTagsForResource`.
async fn stored_tags(emulator: &Emulator, case: &str, arn: &str) -> Value {
    let listed = emulator
        .call(
            "GET",
            &format!("/tags/{}", crate::endpoint::percent_encode(arn)),
            REGION,
            None,
        )
        .await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: expected HTTP 200 from ListTagsForResource, got {} {}",
        listed.status, listed.body
    );
    listed.member("tags").clone()
}

/// RULE: a tag entry is judged by the CEILINGS its key and value shapes publish and not by
/// their floors — an empty value, which `String256`'s `min 1` would refuse, is stored, while
/// a key past `String128`'s maximum and a value past `String256`'s maximum are refused with
/// the modelled `ValidationException` and nothing is stored for them.
///
/// The rows span both members, both bounds of each, one past each, a multi-byte key and
/// value at the maximum (a `@length` counts characters, so those are inside it) and the
/// empty value and key.
#[tokio::test]
async fn a_tag_is_judged_by_the_published_ceilings_and_not_by_the_floors() {
    let emulator = Emulator::new();

    /// The clause a refused KEY earns, naming the whole window the tagging layer holds a key
    /// to, at the member that layer names the tags a call ADDS.
    const KEY_CLAUSE: &str = "at 'addedTags' failed to satisfy constraint: Map keys must \
                              satisfy constraint: [Member must have length less than or equal \
                              to 128, Member must have length greater than or equal to 1]";

    /// The clause a refused VALUE earns: the same member, naming the whole window that layer
    /// holds a value to — whose FLOOR is open, which is why an empty value is served.
    const VALUE_CLAUSE: &str = "at 'addedTags' failed to satisfy constraint: Map value must \
                                satisfy constraint: [Member must have length less than or equal \
                                to 256, Member must have length greater than or equal to 0]";

    // (case, the key, the value, the clause the refusal has to state, if any)
    let rows: Vec<(&str, String, String, Option<String>)> = vec![
        ("a value at the maximum length", "env".to_string(), "v".repeat(TAG_VALUE_MAX), None),
        (
            "a value of multi-byte characters at the maximum",
            "env".to_string(),
            "é".repeat(TAG_VALUE_MAX),
            None,
        ),
        ("an empty value, below the published minimum", "env".to_string(), String::new(), None),
        (
            "a value one character past the maximum",
            "env".to_string(),
            "v".repeat(TAG_VALUE_MAX + 1),
            Some(VALUE_CLAUSE.to_string()),
        ),
        (
            "a value of multi-byte characters past the maximum",
            "env".to_string(),
            "é".repeat(TAG_VALUE_MAX + 1),
            Some(VALUE_CLAUSE.to_string()),
        ),
        ("a key at the minimum length", "k".repeat(TAG_KEY_MIN), "v".to_string(), None),
        ("a key at the maximum length", "k".repeat(TAG_KEY_MAX), "v".to_string(), None),
        (
            "a key of multi-byte characters at the maximum",
            "é".repeat(TAG_KEY_MAX),
            "v".to_string(),
            None,
        ),
        (
            "a key one character past the maximum",
            "k".repeat(TAG_KEY_MAX + 1),
            "v".to_string(),
            Some(KEY_CLAUSE.to_string()),
        ),
        (
            "a key far past the maximum",
            "k".repeat(TAG_KEY_MAX * 8),
            "v".to_string(),
            Some(KEY_CLAUSE.to_string()),
        ),
        (
            "a key of multi-byte characters past the maximum",
            "é".repeat(TAG_KEY_MAX + 1),
            "v".to_string(),
            Some(KEY_CLAUSE.to_string()),
        ),
        (
            "an empty key, below the minimum",
            String::new(),
            "v".to_string(),
            Some(KEY_CLAUSE.to_string()),
        ),
    ];

    // A definition every row's TagResource leg addresses, so both operations that accept a
    // tag map are driven with the same entries.
    let tagged = create(
        &emulator,
        json!({ "suiteDefinitionConfiguration": configuration("tag-target", "g") }),
    )
    .await;
    assert_eq!(
        tagged.status, 200,
        "setup CreateSuiteDefinition failed with {} {}",
        tagged.status, tagged.body
    );
    let tagged_arn = tagged.string("suiteDefinitionArn");

    for (index, (case, key, value, clause)) in rows.into_iter().enumerate() {
        let entries = json!({ key.clone(): value.clone() });
        let created = create(
            &emulator,
            json!({
                "suiteDefinitionConfiguration": configuration(&format!("tag-{index}"), "g"),
                "tags": entries.clone(),
            }),
        )
        .await;
        // The same entries through the operation that tags a resource that already exists:
        // one rule, so the two answer alike.
        let added = emulator
            .call(
                "POST",
                &format!("/tags/{}", crate::endpoint::percent_encode(&tagged_arn)),
                REGION,
                Some(json!({ "tags": entries })),
            )
            .await;

        if let Some(clause) = clause {
            for (operation, answer) in [
                ("CreateSuiteDefinition", &created),
                ("TagResource", &added),
            ] {
                assert_eq!(
                    (answer.status, answer.error_code.as_deref()),
                    // The window a tag entry is held to is the resource-tagging layer's rule,
                    // so its refusal carries that layer's own class and not the shape the
                    // serving operation models.
                    (400, Some("BadRequestException")),
                    "case {case:?} on {operation}: the entry must be refused, got {} {:?} {}",
                    answer.status,
                    answer.error_code,
                    answer.body
                );
                let message = answer
                    .member("message")
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?} on {operation}: no message in {}", answer.body)
                    })
                    .to_string();
                assert!(
                    message.contains(&clause),
                    "case {case:?} on {operation}: the refusal must state {clause:?}, got \
                     {message:?}"
                );
                assert!(
                    !message.contains("bytes]"),
                    "case {case:?} on {operation}: the refusal must quote the value whole, got \
                     {message:?}"
                );
            }
            continue;
        }

        assert_eq!(
            (created.status, created.error_code.as_deref()),
            (200, None),
            "case {case:?}: expected HTTP 200, got {} {:?} {}",
            created.status,
            created.error_code,
            created.body
        );
        let arn = created.string("suiteDefinitionArn");
        let tags = stored_tags(&emulator, case, &arn).await;
        assert_eq!(
            tags,
            json!({ key.clone(): value.clone() }),
            "case {case:?}: the stored tags must be the ones sent, got {tags}"
        );
    }
}

/// RULE: a tag set larger than one resource may hold is refused with the service's own tag
/// quota sentence, whichever operation carries it — the create that mints the resource and
/// the call that tags one that exists.
#[tokio::test]
async fn a_tag_set_past_the_quota_is_refused_with_the_services_own_sentence() {
    let emulator = Emulator::new();
    let quota =
        service_com_amazonaws_iotdeviceadvisor_iotsenateservice::state::MAX_TAGS_PER_RESOURCE;

    // (case, how many entries the create names, whether it is refused)
    let rows: Vec<(&str, usize, bool)> = vec![
        ("one entry short of the quota", quota - 1, false),
        ("exactly the quota", quota, false),
        ("one entry past the quota", quota + 1, true),
        ("far past the quota", quota * 3, true),
    ];

    for (index, (case, count, refused)) in rows.into_iter().enumerate() {
        let tags: serde_json::Map<String, Value> = (0..count)
            .map(|entry| (format!("key-{entry}"), json!("v")))
            .collect();
        let created = create(
            &emulator,
            json!({
                "suiteDefinitionConfiguration": configuration(&format!("quota-{index}"), "g"),
                "tags": tags,
            }),
        )
        .await;

        if !refused {
            assert_eq!(
                (created.status, created.error_code.as_deref()),
                (200, None),
                "case {case:?}: {count} entries must be served, got {} {:?} {}",
                created.status,
                created.error_code,
                created.body
            );
            continue;
        }
        assert_eq!(
            (created.status, created.error_code.as_deref()),
            // The quota is the resource-tagging layer's rule, so the refusal carries that
            // layer's own class.
            (400, Some("BadRequestException")),
            "case {case:?}: {count} entries must be refused, got {} {:?} {}",
            created.status,
            created.error_code,
            created.body
        );
        assert_eq!(
            created.member("message").as_str(),
            Some(
                format!("The resultant tag set must not have more than {quota} user tags.")
                    .as_str()
            ),
            "case {case:?}: the refusal must carry the service's tag quota sentence, got {}",
            created.body
        );
    }
}

/// RULE: what the service does not bound, the STORE bounds — a value past the occupancy
/// ceiling this emulator keeps (far past every bound the model publishes for the member) is
/// refused with the modelled `ValidationException`, so one caller cannot grow one record
/// without limit.
#[tokio::test]
async fn a_value_past_the_stores_occupancy_ceiling_is_refused() {
    use service_com_amazonaws_iotdeviceadvisor_iotsenateservice::state;

    let emulator = Emulator::new();

    let over_long_document = "g".repeat(state::MAX_STORED_ROOT_GROUP_LENGTH + 1);
    let refused = create(
        &emulator,
        json!({
            "suiteDefinitionConfiguration": configuration("over-long-document", &over_long_document),
        }),
    )
    .await;
    assert_eq!(
        (refused.status, refused.error_code.as_deref()),
        (400, Some("ValidationException")),
        "a document past the store's ceiling must be refused, got {} {:?} {}",
        refused.status,
        refused.error_code,
        refused.body
    );

    let over_long_token = "t".repeat(state::MAX_STORED_CLIENT_TOKEN_LENGTH + 1);
    let refused = create(
        &emulator,
        json!({
            "suiteDefinitionConfiguration": configuration("over-long-token", "g"),
            "clientToken": over_long_token,
        }),
    )
    .await;
    assert_eq!(
        (refused.status, refused.error_code.as_deref()),
        (400, Some("ValidationException")),
        "a token past the store's ceiling must be refused, got {} {:?} {}",
        refused.status,
        refused.error_code,
        refused.body
    );

    // The ceiling is the STORE's, not the member's: a value far past what the model
    // publishes and inside the ceiling is still served.
    let served = create(
        &emulator,
        json!({
            "suiteDefinitionConfiguration":
                configuration("inside-the-ceiling", &"g".repeat(state::MAX_STORED_ROOT_GROUP_LENGTH)),
            "clientToken": "t".repeat(state::MAX_STORED_CLIENT_TOKEN_LENGTH),
        }),
    )
    .await;
    assert_eq!(
        served.status, 200,
        "a value inside the store's ceiling must be served, got {} {}",
        served.status, served.body
    );
}

/// RULE: a `maxResults` outside `MaxResults`'s published `range 1..50` is SERVED — a size of
/// zero or less bounds the page by nothing, which is the same request as naming none, and a
/// larger size is the page the caller asked for — and this holds for both listings of this
/// service, which decide their page from one rule.
#[tokio::test]
async fn a_page_size_outside_the_published_range_is_served_by_every_listing() {
    let emulator = Emulator::new();
    let definition = {
        let created = create(
            &emulator,
            json!({ "suiteDefinitionConfiguration": configuration("page-size-suite", "g") }),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "setup CreateSuiteDefinition failed with {} {}",
            created.status, created.body
        );
        created.string("suiteDefinitionId")
    };
    // A second definition, so a page of one is short of the set.
    let second = create(
        &emulator,
        json!({ "suiteDefinitionConfiguration": configuration("page-size-suite-two", "g") }),
    )
    .await;
    assert_eq!(
        second.status, 200,
        "setup CreateSuiteDefinition failed with {} {}",
        second.status, second.body
    );

    // (case, the page size sent, how many entries the first page may hold)
    let rows: Vec<(String, i64, usize)> = vec![
        ("at the published minimum".to_string(), MAX_RESULTS_MIN, 1),
        ("at the published maximum".to_string(), MAX_RESULTS_MAX, 2),
        ("one inside the published maximum".to_string(), MAX_RESULTS_MAX - 1, 2),
        ("one below the published minimum".to_string(), MAX_RESULTS_MIN - 1, 2),
        ("one past the published maximum".to_string(), MAX_RESULTS_MAX + 1, 2),
        ("far past the published maximum".to_string(), MAX_RESULTS_MAX * 1_000, 2),
        ("a negative page size".to_string(), -7, 2),
    ];

    // Both listings, each with the member it answers its page in.
    let listings = [
        ("/suiteDefinitions", "suiteDefinitionInformationList"),
        (
            &format!("/suiteRuns?suiteDefinitionId={definition}") as &str,
            "suiteRunsList",
        ),
    ];

    for (path, member) in listings {
        let separator = if path.contains('?') { '&' } else { '?' };
        for (case, page_size, most) in &rows {
            let case = format!("{path} with maxResults {page_size} ({case})");
            let page = emulator
                .call(
                    "GET",
                    &format!("{path}{separator}maxResults={page_size}"),
                    REGION,
                    None,
                )
                .await;
            assert_eq!(
                (page.status, page.error_code.as_deref()),
                (200, None),
                "case {case:?}: a page size outside the published range must be served, got \
                 {} {:?} {}",
                page.status,
                page.error_code,
                page.body
            );
            let listed = page
                .member(member)
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: no listing in {}", page.body))
                .len();
            assert!(
                listed <= *most,
                "case {case:?}: a page may hold at most {most} entries, got {listed}"
            );
        }
    }
}
