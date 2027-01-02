// SPDX-License-Identifier: CC0-1.0

//! The refusals this service WORDS ITSELF, driven over the wire.
//!
//! The rule under test, one level above the recorded cases:
//!
//! > Where Device Advisor refuses a request by a rule of its OWN rather than by a constraint
//! > the model publishes, the refusal carries that rule's own sentence and not the shared
//! > constraint validator's report: a value outside an enumerated type's set is a value it
//! > could not CONVERT to that type; the member naming the IAM role a device is reached under
//! > is judged by RESOLVING the role, whatever the length of the value; a tag set past the
//! > per-resource quota is refused by the quota; and a paging cursor is judged by its CONTENT,
//! > with one sentence for a value that could not be a cursor at all and another for one that
//! > names no position the listing holds.
//!
//! Each sentence is FIXED but for the parts the rule itself names (the enumerated type, the
//! member, the quota), so every row of a class must earn exactly the same text: the tables
//! below therefore differ along the VALUE sent, the MEMBER it is sent at and the OPERATION it
//! reaches, and assert the one sentence across all of them. A refusal that echoed the request
//! would differ per row, which is what these tables catch.
//!
//! The error SHAPE each refusal names is asserted here too: a refusal about the TAG SET a
//! request carries belongs to the resource-tagging layer in front of this service, so it names
//! that layer's own class in the header a `restJson1` client resolves the shape from and in the
//! body alike, while every refusal the serving operation itself decides names the shape its
//! own model declares.

use serde_json::{json, Map, Value};
use service_com_amazonaws_iotdeviceadvisor_iotsenateservice as iotdeviceadvisor;

use super::{thing_arn, Answer, Emulator, ROLE_ARN};

/// The region every case below signs for.
const REGION: &str = "us-east-1";

/// The status a successful tag mutation answers with: 204 No Content, as AWS answers an
/// operation whose output shape declares no member.
const TAG_MUTATION_STATUS: u16 = 204;

/// A tag map of `count` entries the service accepts every entry of.
fn tag_entries(count: usize) -> Value {
    Value::Object(
        (0..count)
            .map(|index| (format!("key-{index}"), json!("v")))
            .collect::<Map<String, Value>>(),
    )
}

/// A tag map of one entry, built around a key and a value the caller chooses.
fn one_tag(key: &str, value: &str) -> Value {
    Value::Object(
        [(key.to_string(), json!(value))]
            .into_iter()
            .collect::<Map<String, Value>>(),
    )
}

/// The error shape the serving OPERATION raises for a refused input: the one client error
/// every operation of this model declares for one.
const MODELLED_REFUSAL: &str = "ValidationException";

/// The error shape the resource-TAGGING layer in front of this service raises for a tag set
/// it refuses — its own class, which this model declares nowhere.
const TAGGING_REFUSAL: &str = "BadRequestException";

/// The error shape a refusal names, as a `restJson1` client resolves it from
/// `x-amzn-errortype`.
fn error_shape(answer: &Answer) -> String {
    answer.error_code.clone().unwrap_or_default()
}
/// The `message` a refusal carries, or a panic naming the case when it carries none.
fn message(case: &str, answer: &Answer) -> String {
    answer
        .member("message")
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the refusal carries no message, got {}", answer.body)
        })
        .to_string()
}

/// Assert one refused request: the status, the error shape a client branches on, and the
/// whole message, which is the text this service words itself.
fn assert_refused_as(case: &str, answer: &Answer, shape: &str, expected: &str) {
    assert_eq!(
        (answer.status, error_shape(answer).as_str()),
        (400, shape),
        "case {case:?}: expected a 400 {shape}, got {} {:?} {}",
        answer.status,
        answer.error_code,
        answer.body
    );
    assert_eq!(
        message(case, answer),
        expected,
        "case {case:?}: expected the service's own sentence, got {}",
        answer.body
    );
}

/// A configuration naming `name`, with the members every row below leaves alone.
fn configuration(name: &str) -> Value {
    json!({
        "suiteDefinitionName": name,
        "rootGroup": "g",
        "devicePermissionRoleArn": ROLE_ARN,
    })
}

/// An IAM role ARN whose role NAME is `name`: the form `deviceRoleArn` carries.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::000000000000:role/{name}")
}

/// RULE: a value outside an enumerated type's value set is refused with that TYPE's
/// conversion sentence — fixed text naming the type and nothing of the request.
///
/// The rows span the two enumerated types a request of this service carries a value of
/// (source: `smithy_query(query="operation",operation="GetEndpoint")` for
/// `AuthenticationMethod`, and the `Protocol` member of `SuiteDefinitionConfiguration`), the
/// member and operation each travels on, and the ways a value can miss a set: a neighbouring
/// value, a value of another of the service's enumerated types, a differently cased one, an
/// empty one, and a very long one. Every row must earn the SAME sentence for its type, which
/// is what distinguishes a fixed sentence from a templated report.
#[tokio::test]
async fn a_value_outside_an_enumerated_set_is_refused_by_its_type() {
    let emulator = Emulator::new();

    /// The sentence each type's refusal carries, as Device Advisor words it.
    fn conversion(enumerated_type: &str) -> String {
        format!(
            "Invalid request: Cannot convert String to {enumerated_type}, please provide a valid \
             {enumerated_type}"
        )
    }

    // (case, the value sent) — every one outside `AuthenticationMethod`'s set.
    let methods: [(&str, String); 5] = [
        ("a neighbouring version of a permitted value", "SignatureVersion5".to_string()),
        ("a value of another enumerated type", "MqttV5".to_string()),
        ("a permitted value in another case", "signatureversion4".to_string()),
        ("an empty value", String::new()),
        ("a very long value", "X".repeat(600)),
    ];
    for (case, value) in methods {
        let case = format!("GetEndpoint authenticationMethod is {case}");
        let answer = emulator
            .call(
                "GET",
                &format!("/endpoint?authenticationMethod={value}"),
                REGION,
                None,
            )
            .await;
        assert_refused_as(&case, &answer, MODELLED_REFUSAL, &conversion("AuthenticationMethod"));
    }

    // The same rule at the other enumerated member, inside a request body.
    let protocols: [(&str, &str); 3] = [
        ("a neighbouring version of a permitted value", "MqttV6"),
        ("a value of another enumerated type", "SignatureVersion4"),
        ("a permitted value in another case", "mqttv5"),
    ];
    for (case, value) in protocols {
        let case = format!("CreateSuiteDefinition protocol is {case}");
        let mut named = configuration("enumerated-protocol");
        named["protocol"] = json!(value);
        let answer = emulator.create_definition(&named, REGION).await;
        assert_refused_as(&case, &answer, MODELLED_REFUSAL, &conversion("Protocol"));
    }
}

/// RULE: the member naming the IAM role a device under test is reached under is never refused
/// for the LENGTH its shape publishes — that member is judged by RESOLVING the role, so a
/// value outside the bound earns the same role refusal a role that does not resolve earns, and
/// the message does not depend on WHICH way the ARN is unusable.
///
/// The rows span the ways it can be unusable while staying an IAM role ARN: a value past the
/// `len 20..2048` its shape publishes (`AmazonResourceName`), one far past it, one below the
/// floor, and one INSIDE the bound whose role name no IAM could hold (`roleNameType` is
/// `len 1..64`) — and the positions the member is sent at: the first and a later device of a
/// definition, and a `GetEndpoint` request's own member, which the boundary reaches for every
/// row that breaks the published length.
#[tokio::test]
async fn the_device_role_member_is_refused_by_the_role_and_not_by_the_length() {
    let emulator = Emulator::new();

    /// `AmazonResourceName` is `len 20..2048`; source:
    /// `smithy_query(query="shape",shape="DeviceUnderTest")`.
    const ARN_MIN: usize = 20;
    const ARN_MAX: usize = 2048;

    /// The sentence Device Advisor refuses an unusable device role with.
    const ROLE_REFUSAL: &str = "Invalid Request: There is an issue with your deviceRoleArn arn. \
                                Please make sure it\u{2019}s a valid ARN and allow AWS Device \
                                Advisor to assume this.";

    let prefix = "arn:aws:iam::000000000000:role/";
    let at_maximum = role_arn(&"d".repeat(ARN_MAX - prefix.len()));
    let below_minimum = "arn:aws:iam::0:r".to_string();
    // (case, the value sent, whether it breaks the length the member publishes)
    let values: Vec<(String, String, bool)> = vec![
        (
            "one character past the member's maximum".to_string(),
            role_arn(&"d".repeat(ARN_MAX + 1 - prefix.len())),
            true,
        ),
        (
            "far past the member's maximum".to_string(),
            role_arn(&"d".repeat(4 * ARN_MAX)),
            true,
        ),
        (
            "below the member's minimum".to_string(),
            below_minimum.clone(),
            true,
        ),
        (
            "at the member's maximum, naming a role no IAM could hold".to_string(),
            at_maximum.clone(),
            false,
        ),
    ];
    assert!(
        at_maximum.chars().count() == ARN_MAX && below_minimum.chars().count() < ARN_MIN,
        "the rows must sit where the member's published bounds say they do"
    );

    for (case, value, breaks_the_length) in values {
        // The first device of a definition, and a later one beside a device that is named
        // the other way: the member is the same wherever the device sits.
        for (position, devices) in [
            ("the first device", json!([{ "deviceRoleArn": value }])),
            (
                "a later device",
                json!([
                    { "thingArn": thing_arn(1) },
                    { "deviceRoleArn": value },
                ]),
            ),
        ] {
            let case = format!("CreateSuiteDefinition {position} with a role {case}");
            let mut named = configuration("device-role");
            named["devices"] = devices;
            let answer = emulator.create_definition(&named, REGION).await;
            assert_refused_as(&case, &answer, MODELLED_REFUSAL, ROLE_REFUSAL);
        }

        // The same member on the operation that carries a device identity in its query: the
        // boundary is what reaches it there, so the rows it decides are the length ones.
        if breaks_the_length {
            let case = format!("GetEndpoint deviceRoleArn {case}");
            let answer = emulator
                .call(
                    "GET",
                    &format!("/endpoint?deviceRoleArn={value}"),
                    REGION,
                    None,
                )
                .await;
            assert_refused_as(&case, &answer, MODELLED_REFUSAL, ROLE_REFUSAL);
        }
    }

    // A role this emulator's IAM is not mounted to answer about is SERVED: the refusal is
    // grounded in the role, and with no IAM to ask there is nothing to refuse it by.
    let mut served = configuration("device-role-served");
    served["devices"] = json!([{ "deviceRoleArn": ROLE_ARN }]);
    let created = emulator.create_definition(&served, REGION).await;
    assert_eq!(
        created.status, 200,
        "case \"a role name IAM could hold\": expected the definition to be created, got {} {}",
        created.status, created.body
    );
}

/// RULE: a tag set is refused by the rules the resource-tagging layer in front of this
/// service applies to one — a key or a value outside the window that layer holds it to, stated
/// as one clause at the member the LAYER names the tags a call adds (`addedTags`), quoting the
/// map and naming the whole window; and a set past the per-resource quota, stated in the
/// quota's own sentence naming only the quota.
///
/// The rows span every operation that accepts a tag map, both halves of the map, entry counts
/// at the quota and past it — and the FLOOR the layer's value window leaves open, which is why
/// an empty value is served where `String256`'s `min 1` would refuse it.
#[tokio::test]
async fn a_tag_set_is_refused_by_the_rules_the_service_applies_to_one() {
    let emulator = Emulator::new();

    /// `TagMap`'s key targets `String128` and its value `String256`, and the map itself is
    /// `len 0..50`; source:
    /// `smithy_query(query="shape",shape="TagMap,String128,String256")`.
    const TAG_KEY_MAX: usize = 128;
    const TAG_VALUE_MAX: usize = 256;
    const TAG_QUOTA: usize = 50;

    /// The member the tagging layer reports the tags a call ADDS under — not the wire member
    /// name `tags` the model binds the map to.
    const ADDED_TAGS: &str = "addedTags";

    // The sentence a set past the per-resource quota is refused with: fixed but for the
    // quota itself.
    let quota_refusal =
        format!("The resultant tag set must not have more than {TAG_QUOTA} user tags.");

    let long_value = "v".repeat(TAG_VALUE_MAX + 1);
    let long_key = "k".repeat(TAG_KEY_MAX + 1);
    // (case, the entries, the refusal expected, or `None` for a set the service serves)
    let rows: Vec<(String, Value, Option<String>)> = vec![
        ("a set at the quota".to_string(), tag_entries(TAG_QUOTA), None),
        (
            "one entry past the quota".to_string(),
            tag_entries(TAG_QUOTA + 1),
            Some(quota_refusal.clone()),
        ),
        (
            "far past the quota".to_string(),
            tag_entries(TAG_QUOTA * 3),
            Some(quota_refusal.clone()),
        ),
        (
            "a value one character past the layer's window".to_string(),
            one_tag("env", &long_value),
            Some(format!(
                "1 validation error detected: Value '{{env={long_value}}}' at '{ADDED_TAGS}' \
                 failed to satisfy constraint: Map value must satisfy constraint: [Member must \
                 have length less than or equal to 256, Member must have length greater than \
                 or equal to 0]"
            )),
        ),
        (
            "an empty value, which the layer's window admits".to_string(),
            one_tag("env", ""),
            None,
        ),
        (
            "a key one character past the layer's window".to_string(),
            one_tag(&long_key, "v"),
            Some(format!(
                "1 validation error detected: Value '{{{long_key}=v}}' at '{ADDED_TAGS}' failed \
                 to satisfy constraint: Map keys must satisfy constraint: [Member must have \
                 length less than or equal to 128, Member must have length greater than or \
                 equal to 1]"
            )),
        ),
    ];

    for (index, (case, entries, expected)) in rows.into_iter().enumerate() {
        // A definition of its own per row, so the tag set one row LEAVES on a resource cannot
        // decide the next row's answer.
        let tagged = emulator
            .create_definition(&configuration(&format!("tag-target-{index}")), REGION)
            .await;
        assert_eq!(
            tagged.status, 200,
            "case {case:?}: setup CreateSuiteDefinition failed with {} {}",
            tagged.status, tagged.body
        );
        let tagged_arn = tagged.string("suiteDefinitionArn");
        let tagged_id = tagged.string("suiteDefinitionId");
        let created = emulator
            .call(
                "POST",
                "/suiteDefinitions",
                REGION,
                Some(json!({
                    "suiteDefinitionConfiguration": configuration(&format!("tag-set-{index}")),
                    "tags": entries.clone(),
                })),
            )
            .await;
        let added = emulator
            .call(
                "POST",
                &format!("/tags/{}", crate::endpoint::percent_encode(&tagged_arn)),
                REGION,
                Some(json!({ "tags": entries.clone() })),
            )
            .await;
        // The third operation that carries a tag set of its own: a run the start mints.
        let started = emulator
            .call(
                "POST",
                &format!("/suiteDefinitions/{tagged_id}/suiteRuns"),
                REGION,
                Some(json!({
                    "suiteRunConfiguration": {
                        "primaryDevice": { "thingArn": thing_arn(index) },
                    },
                    "tags": entries,
                })),
            )
            .await;

        match &expected {
            None => {
                assert_eq!(
                    created.status, 200,
                    "case {case:?} on CreateSuiteDefinition: the set must be served, got {} {}",
                    created.status, created.body
                );
                assert_eq!(
                    added.status, TAG_MUTATION_STATUS,
                    "case {case:?} on TagResource: the set must be served, got {} {}",
                    added.status, added.body
                );
                assert_eq!(
                    started.status, 200,
                    "case {case:?} on StartSuiteRun: the set must be served, got {} {}",
                    started.status, started.body
                );
            }
            Some(refusal) => {
                for (operation, answer) in [
                    ("CreateSuiteDefinition", &created),
                    ("TagResource", &added),
                    ("StartSuiteRun", &started),
                ] {
                    assert_refused_as(
                        &format!("{case} on {operation}"),
                        answer,
                        TAGGING_REFUSAL,
                        refusal,
                    );
                }
            }
        }
    }
}

/// RULE: a refusal about the TAG SET a request carries names the resource-tagging layer's own
/// error shape, in the header a `restJson1` client resolves it from and in the body alike,
/// while every refusal the serving operation itself decides names the shape its model
/// declares.
///
/// The rows span the refusals the layer answers (the quota, a value outside its window), the
/// operations that carry a tag set (a create and the tagging surface), and the refusals beside
/// them that are the operations' own (a refused input, a missing resource).
#[tokio::test]
async fn a_tag_set_refusal_names_the_tagging_layers_shape_and_others_the_models() {
    let emulator = Emulator::new();

    // The two refusals the layer decides, on the create that carries a tag set.
    let past_the_quota = emulator
        .call(
            "POST",
            "/suiteDefinitions",
            REGION,
            Some(json!({
                "suiteDefinitionConfiguration": configuration("errortype-quota"),
                "tags": tag_entries(51),
            })),
        )
        .await;
    let outside_the_window = emulator
        .call(
            "POST",
            "/suiteDefinitions",
            REGION,
            Some(json!({
                "suiteDefinitionConfiguration": configuration("errortype-window"),
                "tags": one_tag("env", &"v".repeat(257)),
            })),
        )
        .await;
    for (case, answer) in [
        ("a tag set past the quota", &past_the_quota),
        ("a tag value outside the layer's window", &outside_the_window),
    ] {
        assert_eq!(
            (answer.status, error_shape(answer).as_str()),
            (400, TAGGING_REFUSAL),
            "case {case:?}: the layer's class is what a client branches on, got {} {:?} {}",
            answer.status,
            answer.error_code,
            answer.body
        );
        assert_eq!(
            answer.error_code.as_deref(),
            Some(TAGGING_REFUSAL),
            "case {case:?}: the header names that shape and nothing else, got {:?}",
            answer.error_code
        );
        assert_eq!(
            answer.body["__type"].as_str(),
            Some(TAGGING_REFUSAL),
            "case {case:?}: the body names the same shape, got {}",
            answer.body
        );
    }

    // Beside them, the refusals the operations themselves decide keep the model's shapes.
    let modelled: [(&str, &str, Answer); 4] = [
        (
            "GetEndpoint with a value outside an enumerated set",
            MODELLED_REFUSAL,
            emulator
                .call("GET", "/endpoint?authenticationMethod=nope", REGION, None)
                .await,
        ),
        (
            "ListSuiteDefinitions with a cursor it never issued",
            MODELLED_REFUSAL,
            emulator
                .call("GET", "/suiteDefinitions?nextToken=nope-nope", REGION, None)
                .await,
        ),
        (
            "CreateSuiteDefinition with an unusable device role",
            MODELLED_REFUSAL,
            {
                let mut named = configuration("errortype-role");
                named["devices"] = json!([{ "deviceRoleArn": role_arn(&"d".repeat(2100)) }]);
                emulator.create_definition(&named, REGION).await
            },
        ),
        (
            "GetSuiteDefinition naming no stored definition",
            "ResourceNotFoundException",
            emulator
                .call("GET", "/suiteDefinitions/nosuchdefini", REGION, None)
                .await,
        ),
    ];
    for (case, shape, answer) in modelled {
        assert_eq!(
            error_shape(&answer),
            shape,
            "case {case:?}: expected the shape this operation's model declares, got {:?} {}",
            answer.error_code,
            answer.body
        );
    }
}

/// RULE: a paging cursor is judged by its CONTENT and not by the length its shape publishes,
/// with one sentence for a value that could not be a cursor this service rendered and another
/// for a decodable value naming no position the listing holds.
///
/// The rows span both listings, both sentences, and the length of the token: past the
/// `len 0..2000` its shape publishes, at that maximum, and far inside it — so the check that
/// owns the refusal is the content check at every length.
#[tokio::test]
async fn a_paging_cursor_is_judged_by_its_content_at_every_length() {
    let emulator = Emulator::new();
    crate::shared_paging_rule::seed(&emulator).await;

    /// `Token` is `len 0..2000`; source:
    /// `smithy_query(query="operation",operation="ListSuiteDefinitions")`.
    const TOKEN_MAX: usize = 2000;

    /// The sentence a value that could not be a cursor at all is refused with.
    const NOT_A_CURSOR: &str = "Invalid Request: encryptedString is not a valid Base64 encoded \
                                string";

    /// The sentence a decodable cursor naming no position of the listed set is refused with.
    const NOT_THIS_LISTING: &str = "Invalid Request: Decryption failed because the token \
                                    provided is invalid.";

    // Every token this service ISSUES is a value the first check accepts, which is what makes
    // the second check the one that decides an issued-looking cursor.
    for _ in 0..8 {
        let issued = iotdeviceadvisor::state::new_resource_id();
        assert!(
            iotdeviceadvisor::state::is_base64_rendered(&issued),
            "a cursor this service renders must pass the cursor-form check, got {issued:?}"
        );
    }

    // (case, the token, the sentence it earns)
    let rows: Vec<(String, String, &str)> = vec![
        (
            "a value outside the cursor alphabet".to_string(),
            "not-a-token".to_string(),
            NOT_A_CURSOR,
        ),
        (
            "a value outside the cursor alphabet, far past the published maximum".to_string(),
            "not-a-token-".repeat(TOKEN_MAX),
            NOT_A_CURSOR,
        ),
        (
            "one character past the token's published maximum".to_string(),
            "A".repeat(TOKEN_MAX + 1),
            NOT_A_CURSOR,
        ),
        (
            "at the token's published maximum, which is a cursor form".to_string(),
            "A".repeat(TOKEN_MAX),
            NOT_THIS_LISTING,
        ),
        (
            "a cursor form far past the published maximum".to_string(),
            "A".repeat(4 * TOKEN_MAX),
            NOT_THIS_LISTING,
        ),
        (
            "a freshly minted id no listing handed out".to_string(),
            iotdeviceadvisor::state::new_resource_id(),
            NOT_THIS_LISTING,
        ),
        (
            "a short cursor form naming no position".to_string(),
            "abcd".to_string(),
            NOT_THIS_LISTING,
        ),
    ];

    for (case, token, expected) in rows {
        for listing in &crate::shared_paging_rule::LISTINGS {
            let case = format!("{} with {case}", listing.path);
            let refused = emulator
                .call(
                    "GET",
                    &format!("{}?nextToken={token}", listing.path),
                    REGION,
                    None,
                )
                .await;
            assert_refused_as(&case, &refused, MODELLED_REFUSAL, expected);
            assert!(
                refused.member(listing.list).is_null(),
                "case {case:?}: a refusal carries no page of entries, got {}",
                refused.body
            );
        }
    }
}
