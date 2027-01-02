// SPDX-License-Identifier: CC0-1.0

//! What `CreateWebFunction` SAYS when it refuses a request for a constraint its input breaks,
//! driven over the wire through the same router the emulator mounts.
//!
//! RULE, one level above the recorded cases: **a request this service refuses for a constraint
//! of its model is answered with `ValidationException` and AWS's counted envelope, whose clause
//! states the member path, the value the request carried and the requirement it broke** — and
//! five halves of that sentence are the ones this suite pins, each a property of the MODEL
//! rather than of one request:
//!
//! * a `@pattern` requirement names the expression the SERVICE publishes: the model's text
//!   without the pair of whole-value anchors it is written with, and the wider published
//!   alternation for the member whose service-side expression is wider than the model's;
//! * a constraint broken by one scalar ELEMENT of a collection is stated at that COLLECTION
//!   member — the path carrying no position, the value being the whole collection the request
//!   carried, the requirement being every constraint the element shape declares, nested — so
//!   one offending element and two are ONE validation error;
//! * a clause that quotes a value quotes the value the request carried, WHOLE, however long it
//!   was;
//! * a map's KEY is a constrained leaf like any other, so a key outside its shape refuses the
//!   request and stores nothing; the clause quotes the map it was held in, except for a
//!   `@sensitive` map, whose clause states no value at all — and a map's scalar VALUE is
//!   judged and stated exactly the same way, under its own shape's declared set;
//! * where ONE member broke several constraints, its `@pattern` clause is stated BEFORE its
//!   other clauses: the expression is the shape of the value and every other requirement is a
//!   bound on it.
//!
//! The rows span what each rule generalises over: which member carried the value, at which
//! depth, which constraint class it broke, and the bounds themselves. Every expected sentence
//! is written out here — never taken from the service's own constants — so a case pins the
//! wording a client reads.

use serde_json::{json, Value};

use super::web_function_lifecycle::{build_config, expected_arn, role_arn, Emulator, Reply};

/// The Region every call here signs with.
const REGION: &str = "us-east-1";

/// The fixed text every constraint clause of one broken constraint is wrapped in.
fn one_error(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// The clause a value that broke a `@pattern` earns: the value as the request sent it, the
/// member it arrived at, and the expression the service publishes for it.
fn pattern_clause(value: &str, member_path: &str, published: &str) -> String {
    one_error(&format!(
        "Value '{value}' at '{member_path}' failed to satisfy constraint: Member must satisfy \
         regular expression pattern: {published}"
    ))
}

/// The clause a value longer than a `@length` maximum earns: the value as the request sent it,
/// whole, the member it arrived at, and the maximum.
fn too_long_clause(value: &str, member_path: &str, max: usize) -> String {
    one_error(&format!(
        "Value '{value}' at '{member_path}' failed to satisfy constraint: Member must have \
         length less than or equal to {max}"
    ))
}

/// A `serviceConfig` good enough for a create that is refused for something else.
fn service_config(case: &str) -> Value {
    json!({ "executionRoleArn": role_arn(case) })
}

/// A `revisionConfig` good enough for a create that is refused for something else.
fn revision_config(case: &str) -> Value {
    json!({
        "buildConfig": build_config("nodejs24.x", "demo-bucket", "app.zip", None),
        "serviceConfig": service_config(case),
    })
}

/// `PUT /web-functions` with `body`.
async fn create(emulator: &Emulator, body: Value) -> Reply {
    emulator.send("PUT", "/web-functions", REGION, Some(body)).await
}

/// Assert `reply` is the modelled `ValidationException` stating `expected`.
fn assert_refused(case: &str, reply: &Reply, expected: &str) {
    assert_eq!(
        reply.status, 400,
        "case {case:?}: expected HTTP 400, got {} with {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error(),
        "ValidationException",
        "case {case:?}: expected ValidationException, got {:?}",
        reply.body
    );
    assert_eq!(
        reply.string("message").as_deref(),
        Some(expected),
        "case {case:?}: expected the message {expected:?}, got {:?}",
        reply.body
    );
}

/// Assert the function `name` was never created, read back through `GetWebFunction`.
async fn assert_nothing_created(case: &str, emulator: &Emulator, name: &str) {
    let read = emulator
        .send("GET", &format!("/web-functions/{name}"), REGION, None)
        .await;
    assert_eq!(
        read.status, 404,
        "case {case:?}: a refused create stores nothing, got {} with {:?}",
        read.status, read.body
    );
    let expected = format!("The function {} does not exist.", expected_arn(REGION, name));
    assert_eq!(
        read.string("message").as_deref(),
        Some(expected.as_str()),
        "case {case:?}: expected the absent-function message, got {:?}",
        read.body
    );
}

/// RULE's first half: a `@pattern` requirement names the expression the service publishes —
/// the model's text without the pair of whole-value anchors, and the wider alternation for the
/// runtime, which the service accepts either form of.
///
/// The rows span what the rendering generalises over: the member the value arrived at and its
/// depth (four levels down inside `revisionConfig`, two, and one), and whether the published
/// expression is the model's own text unanchored or wider than it.
#[tokio::test]
async fn a_pattern_refusal_states_the_published_expression() {
    let emulator = Emulator::new();
    // (case, the create body, the value, the member path, the published expression)
    let rows: Vec<(&str, Value, String, &str, &str)> = vec![
        (
            "a logGroup carrying a colon",
            json!({
                "functionName": "pattern-log-group",
                "revisionConfig": {
                    "buildConfig": build_config("nodejs24.x", "demo-bucket", "app.zip", None),
                    "serviceConfig": {
                        "executionRoleArn": role_arn("pattern-log-group"),
                        "telemetryConfig": {
                            "loggingConfig": { "logGroup": "/sim2real/web/app:app" },
                        },
                    },
                },
            }),
            "/sim2real/web/app:app".to_string(),
            "revisionConfig.serviceConfig.telemetryConfig.loggingConfig.logGroup",
            r"[a-zA-Z0-9\.\-_/#]+",
        ),
        (
            "a runtime off the identifier form",
            json!({
                "functionName": "pattern-runtime",
                "revisionConfig": {
                    "buildConfig": build_config("nodejs24.X", "demo-bucket", "app.zip", None),
                    "serviceConfig": service_config("pattern-runtime"),
                },
            }),
            "nodejs24.X".to_string(),
            "revisionConfig.buildConfig.runtimeConfig.runtime",
            r"([a-z][a-z0-9]*(\.[a-z0-9]+)*|arn:(aws[a-z-]*):lambda:[a-z0-9-]+:[0-9]{12}:.+)",
        ),
        (
            "an execution role that is no IAM role ARN",
            json!({
                "functionName": "pattern-role",
                "revisionConfig": {
                    "buildConfig": build_config("nodejs24.x", "demo-bucket", "app.zip", None),
                    "serviceConfig": { "executionRoleArn": "arn:aws:iam::123456789012:user/nobody" },
                },
            }),
            "arn:aws:iam::123456789012:user/nobody".to_string(),
            "revisionConfig.serviceConfig.executionRoleArn",
            r"arn:(aws[a-z-]*):iam::[0-9]{12}:role/[a-zA-Z0-9+=,.@_/-]+",
        ),
        (
            "a code bucket outside the bucket-name alphabet",
            json!({
                "functionName": "pattern-bucket",
                "revisionConfig": {
                    "buildConfig": build_config("nodejs24.x", "Demo_Bucket", "app.zip", None),
                    "serviceConfig": service_config("pattern-bucket"),
                },
            }),
            "Demo_Bucket".to_string(),
            "revisionConfig.buildConfig.codeConfig.s3Object.bucket",
            r"([a-z0-9][a-z0-9\.\-]{1,61}[a-z0-9])",
        ),
    ];
    for (case, body, value, member_path, published) in rows {
        let reply = create(&emulator, body).await;
        assert_refused(case, &reply, &pattern_clause(&value, member_path, published));
    }
}

/// RULE's second half: a constraint broken by a scalar ELEMENT of a collection is stated at
/// that collection member, quoting the whole collection the request carried and nesting every
/// requirement the element shape declares.
///
/// The rows span what the grouping generalises over: which collection carried the element
/// (the endpoint configuration's `regions` on the function create, and the endpoint create's
/// own `regions` member), which constraint the element broke (the expression, and the length
/// floor an empty element falls under), how many of its elements were at fault, and where the
/// offending element sits among the others.
#[tokio::test]
async fn an_element_constraint_is_stated_at_its_collection() {
    let emulator = Emulator::new();
    // The whole set `Region` declares, in the order a clause states it: `@length(1..50)` then
    // `@pattern` (source: `smithy_query(query="shape", shape="RegionList")`).
    let region_set = "Member must satisfy constraint: [Member must have length less than or \
                      equal to 50, Member must have length greater than or equal to 1, Member \
                      must satisfy regular expression pattern: ([a-z]{2,}-){2,}[0-9]]";
    // (case, the regions the create asks for, the collection as the clause quotes it)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "a Region in upper case",
            json!(["US-WEST-2"]),
            "[US-WEST-2]",
        ),
        (
            "a Region with its numeric suffix dropped",
            json!(["us-west-"]),
            "[us-west-]",
        ),
        (
            "an offending Region beside a well-formed one",
            json!(["us-west-2", "EU-WEST-1"]),
            "[us-west-2, EU-WEST-1]",
        ),
        (
            "two offending Regions, which are one validation error",
            json!(["US-WEST-2", "EU-WEST-1"]),
            "[US-WEST-2, EU-WEST-1]",
        ),
        (
            "an empty Region, under the element length floor",
            json!([""]),
            "[]",
        ),
    ];
    for (case, regions, quoted) in rows {
        let reply = create(
            &emulator,
            json!({
                "functionName": "element-regions",
                "revisionConfig": revision_config("element-regions"),
                "endpointConfig": {
                    "endpointName": "site",
                    "endpointType": "PerRegion",
                    "authType": "IamAuth",
                    "regions": regions,
                },
            }),
        )
        .await;
        assert_refused(
            case,
            &reply,
            &one_error(&format!(
                "Value '{quoted}' at 'endpointConfig.regions' failed to satisfy constraint: \
                 {region_set}"
            )),
        );
    }

    // The same rule one operation along: the endpoint create carries the list itself, so the
    // clause is stated at its own top-level member.
    let created = create(
        &emulator,
        json!({
            "functionName": "element-regions-endpoint",
            "revisionConfig": revision_config("element-regions-endpoint"),
        }),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "the function the endpoint create addresses must exist, got {} with {:?}",
        created.status, created.body
    );
    let reply = emulator
        .send(
            "PUT",
            "/web-functions/element-regions-endpoint/endpoints",
            REGION,
            Some(json!({
                "endpointName": "site",
                "endpointType": "PerRegion",
                "authType": "IamAuth",
                "regions": ["US-WEST-2"],
            })),
        )
        .await;
    assert_refused(
        "the endpoint create's own regions",
        &reply,
        &one_error(&format!(
            "Value '[US-WEST-2]' at 'regions' failed to satisfy constraint: {region_set}"
        )),
    );
}

/// RULE's third half: a clause that quotes a value quotes the value the request carried,
/// WHOLE, however long it was — never a prefix of it and never a count of its bytes.
///
/// The rows span what the echo generalises over: the member the value arrived at and its
/// depth, the `@length` maximum it broke (256 and 1024), and how far past that maximum the
/// value is (one character, and far beyond it).
#[tokio::test]
async fn an_over_length_refusal_echoes_the_whole_value() {
    let emulator = Emulator::new();
    // (case, the length, the member path, the maximum, the create body built from the value)
    #[allow(clippy::type_complexity)]
    let rows: Vec<(&str, usize, &str, usize, fn(&str) -> Value)> = vec![
        (
            "an endpointName one character past its maximum",
            257,
            "endpointConfig.endpointName",
            256,
            |value| {
                json!({
                    "functionName": "echo-endpoint-name",
                    "revisionConfig": revision_config("echo-endpoint-name"),
                    "endpointConfig": {
                        "endpointName": value,
                        "endpointType": "HomeRegion",
                        "authType": "IamAuth",
                    },
                })
            },
        ),
        (
            "a revision description one character past its maximum",
            257,
            "revisionConfig.description",
            256,
            |value| {
                json!({
                    "functionName": "echo-description",
                    "revisionConfig": {
                        "description": value,
                        "buildConfig": build_config("nodejs24.x", "demo-bucket", "app.zip", None),
                        "serviceConfig": service_config("echo-description"),
                    },
                })
            },
        ),
        (
            "a code object version id one character past its maximum",
            1025,
            "revisionConfig.buildConfig.codeConfig.s3Object.versionId",
            1024,
            |value| {
                json!({
                    "functionName": "echo-version-id",
                    "revisionConfig": {
                        "buildConfig": build_config(
                            "nodejs24.x",
                            "demo-bucket",
                            "app.zip",
                            Some(value),
                        ),
                        "serviceConfig": service_config("echo-version-id"),
                    },
                })
            },
        ),
        (
            "a code object key far past its maximum",
            4096,
            "revisionConfig.buildConfig.codeConfig.s3Object.key",
            1024,
            |value| {
                json!({
                    "functionName": "echo-key",
                    "revisionConfig": {
                        "buildConfig": build_config("nodejs24.x", "demo-bucket", value, None),
                        "serviceConfig": service_config("echo-key"),
                    },
                })
            },
        ),
    ];
    for (case, length, member_path, max, body) in rows {
        let value = "m".repeat(length);
        let reply = create(&emulator, body(&value)).await;
        assert_refused(case, &reply, &too_long_clause(&value, member_path, max));
    }
}

/// RULE's fourth half, for an ordinary map: a tag key outside the modelled `TagKey` refuses
/// the create, the clause quotes the map the request carried, and nothing is stored.
///
/// The rows span what the key shape generalises over: which part of it the key breaks (the
/// alphabet in ASCII and beyond it, and the length floor), and whether the offending key sits
/// alone or beside a well-formed one.
#[tokio::test]
async fn a_tag_key_outside_its_shape_refuses_the_create() {
    let emulator = Emulator::new();
    // The whole set `TagKey` declares, in the order a clause states it (source:
    // `smithy_query(query="shape", shape="Tags")`).
    let key_set = "Map keys must satisfy constraint: [Member must have length less than or \
                   equal to 128, Member must have length greater than or equal to 1, Member \
                   must satisfy regular expression pattern: [a-zA-Z0-9 _\\.:/=+\\-@]+]";
    // (case, the tags the create carries, the map as the clause quotes it)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "a key carrying a character outside the set",
            json!({ "cost#centre": "outside the set" }),
            "{cost#centre=outside the set}",
        ),
        (
            "a key carrying another character outside the set",
            json!({ "cost$centre": "outside the set" }),
            "{cost$centre=outside the set}",
        ),
        (
            "a key carrying a non-ASCII letter",
            json!({ "coût": "accented" }),
            "{coût=accented}",
        ),
        (
            "an empty key, under the length floor",
            json!({ "": "nameless" }),
            "{=nameless}",
        ),
        (
            "an offending key beside a well-formed one, quoted in key order",
            json!({ "team": "web", "cost!centre": "no" }),
            "{cost!centre=no, team=web}",
        ),
    ];
    for (case, tags, quoted) in rows {
        let name = "tag-key-refused";
        let reply = create(
            &emulator,
            json!({
                "functionName": name,
                "revisionConfig": revision_config(name),
                "tags": tags,
            }),
        )
        .await;
        assert_refused(
            case,
            &reply,
            &one_error(&format!(
                "Value '{quoted}' at 'tags' failed to satisfy constraint: {key_set}"
            )),
        );
        assert_nothing_created(case, &emulator, name).await;
    }

    // The other side of the rule: a key the shape admits is applied, so the rows above are
    // refusals of the key and not of tagging.
    let accepted = create(
        &emulator,
        json!({
            "functionName": "tag-key-admitted",
            "revisionConfig": revision_config("tag-key-admitted"),
            "tags": { "cost:centre": "admitted", "team/web": "admitted" },
        }),
    )
    .await;
    assert_eq!(
        accepted.status, 202,
        "case an admitted key: expected 202, got {} with {:?}",
        accepted.status, accepted.body
    );
}

/// RULE's fourth half, for a `@sensitive` map: an environment-variable name outside the
/// modelled key shape refuses the create, the clause states NO value — neither the name nor
/// the value beside it — and nothing is stored.
///
/// The rows span what the key shape generalises over: which part of it the name breaks (the
/// length floor, the leading-letter rule and the alphabet after the first character), and
/// whether the offending name sits alone or beside a well-formed one.
#[tokio::test]
async fn an_environment_variable_name_outside_its_shape_refuses_the_create() {
    let emulator = Emulator::new();
    // The set the `EnvironmentVariables` key declares: a length FLOOR and the expression, with
    // no ceiling, because the shape declares none (source:
    // `smithy_query(query="shape", shape="EnvironmentVariables")`).
    let key_set = "Map keys must satisfy constraint: [Member must have length greater than or \
                   equal to 1, Member must satisfy regular expression pattern: \
                   [a-zA-Z]([a-zA-Z0-9_])*]";
    // (case, the environment variables the create carries, a value none of the answer may hold)
    let rows: Vec<(&str, Value, &str)> = vec![
        ("an empty name", json!({ "": "nameless" }), "nameless"),
        (
            "a name beginning with a digit",
            json!({ "9LIVES": "nine" }),
            "nine",
        ),
        (
            "a name carrying a hyphen",
            json!({ "STAGE-LABEL": "beta" }),
            "beta",
        ),
        (
            "an offending name beside a well-formed one",
            json!({ "GREETING": "hello", "_LEADING": "underscore" }),
            "underscore",
        ),
    ];
    for (case, variables, secret) in rows {
        let name = "environment-name-refused";
        let reply = create(
            &emulator,
            json!({
                "functionName": name,
                "revisionConfig": {
                    "buildConfig": build_config("nodejs24.x", "demo-bucket", "app.zip", None),
                    "serviceConfig": {
                        "executionRoleArn": role_arn(name),
                        "environmentVariables": variables,
                    },
                },
            }),
        )
        .await;
        assert_refused(
            case,
            &reply,
            &one_error(&format!(
                "Value at 'revisionConfig.serviceConfig.environmentVariables' failed to satisfy \
                 constraint: {key_set}"
            )),
        );
        assert!(
            !reply.string("message").unwrap_or_default().contains(secret),
            "case {case:?}: a sensitive map's clause discloses no value, got {:?}",
            reply.body
        );
        assert_nothing_created(case, &emulator, name).await;
    }

    // The other side of the rule: a name the shape admits is applied, so the rows above are
    // refusals of the name and not of environment variables.
    let accepted = create(
        &emulator,
        json!({
            "functionName": "environment-name-admitted",
            "revisionConfig": {
                "buildConfig": build_config("nodejs24.x", "demo-bucket", "app.zip", None),
                "serviceConfig": {
                    "executionRoleArn": role_arn("environment-name-admitted"),
                    "environmentVariables": { "GREETING": "hello", "Tier_2": "standard" },
                },
            },
        }),
    )
    .await;
    assert_eq!(
        accepted.status, 202,
        "case an admitted name: expected 202, got {} with {:?}",
        accepted.status, accepted.body
    );
}

/// RULE's fourth half for the VALUE side of the same two maps: a tag value outside the
/// modelled value shape refuses the create, the clause quotes the map the request carried, and
/// nothing is stored.
///
/// The rows span what the value shape generalises over: which part of it the value breaks (the
/// alphabet in ASCII and beyond it, and the length ceiling), and whether the offending value
/// sits alone or beside a well-formed one.
#[tokio::test]
async fn a_tag_value_outside_its_shape_refuses_the_create() {
    let emulator = Emulator::new();
    // The whole set the `Tags` VALUE declares, in the order a clause states it (source:
    // `smithy_query(query="shape", shape="Tags")`).
    let value_set = "Map value must satisfy constraint: [Member must have length less than or \
                     equal to 256, Member must have length greater than or equal to 0, Member \
                     must satisfy regular expression pattern: [a-zA-Z0-9 _\\.:/=+\\-@]*]";
    let past_the_ceiling = "v".repeat(257);
    // (case, the tags the create carries, the map as the clause quotes it)
    let rows: Vec<(&str, Value, String)> = vec![
        (
            "a value carrying a character outside the set",
            json!({ "cost-centre": "out#side" }),
            "{cost-centre=out#side}".to_string(),
        ),
        (
            "a value carrying another character outside the set",
            json!({ "cost-centre": "out$side" }),
            "{cost-centre=out$side}".to_string(),
        ),
        (
            "a value carrying a non-ASCII letter",
            json!({ "cost": "coût" }),
            "{cost=coût}".to_string(),
        ),
        (
            "a value one character past the length ceiling",
            json!({ "k": past_the_ceiling.clone() }),
            format!("{{k={past_the_ceiling}}}"),
        ),
        (
            "an offending value beside a well-formed one, quoted in key order",
            json!({ "team": "web", "cost": "no!" }),
            "{cost=no!, team=web}".to_string(),
        ),
    ];
    for (case, tags, quoted) in rows {
        let name = "tag-value-refused";
        let reply = create(
            &emulator,
            json!({
                "functionName": name,
                "revisionConfig": revision_config(name),
                "tags": tags,
            }),
        )
        .await;
        assert_refused(
            case,
            &reply,
            &one_error(&format!(
                "Value '{quoted}' at 'tags' failed to satisfy constraint: {value_set}"
            )),
        );
        assert_nothing_created(case, &emulator, name).await;
    }

    // The other side of the rule: a value the shape admits is applied — the empty string and a
    // value at the ceiling included — so the rows above are refusals of the value and not of
    // tagging.
    let accepted = create(
        &emulator,
        json!({
            "functionName": "tag-value-admitted",
            "revisionConfig": revision_config("tag-value-admitted"),
            "tags": {
                "empty": "",
                "punctuation": "a b_c.d:e/f=g+h-i@j",
                "at-the-ceiling": "v".repeat(256),
            },
        }),
    )
    .await;
    assert_eq!(
        accepted.status, 202,
        "case an admitted value: expected 202, got {} with {:?}",
        accepted.status, accepted.body
    );
}

/// RULE's fourth half for the VALUE side of the `@sensitive` map: an environment-variable
/// value outside the modelled value shape refuses the create, the clause states NO value —
/// neither the value nor the name it arrived under — and nothing is stored.
///
/// The rows span what the value shape generalises over: the one constraint it declares (the
/// length floor), and whether the offending value sits alone or beside a well-formed one.
#[tokio::test]
async fn an_environment_variable_value_outside_its_shape_refuses_the_create() {
    let emulator = Emulator::new();
    // The set the `EnvironmentVariables` VALUE declares: a length FLOOR alone, because the
    // shape declares nothing else (source: `smithy_query(query="shape",
    // shape="EnvironmentVariables")`).
    let value_set = "Map value must satisfy constraint: [Member must have length greater than \
                     or equal to 1]";
    // (case, the environment variables the create carries, a name none of the answer may hold)
    let rows: Vec<(&str, Value, &str)> = vec![
        ("an empty value", json!({ "GREETING": "" }), "GREETING"),
        (
            "an empty value beside a well-formed one",
            json!({ "GREETING": "hello", "STAGE": "" }),
            "STAGE",
        ),
    ];
    for (case, variables, secret) in rows {
        let name = "environment-value-refused";
        let reply = create(
            &emulator,
            json!({
                "functionName": name,
                "revisionConfig": {
                    "buildConfig": build_config("nodejs24.x", "demo-bucket", "app.zip", None),
                    "serviceConfig": {
                        "executionRoleArn": role_arn(name),
                        "environmentVariables": variables,
                    },
                },
            }),
        )
        .await;
        assert_refused(
            case,
            &reply,
            &one_error(&format!(
                "Value at 'revisionConfig.serviceConfig.environmentVariables' failed to satisfy \
                 constraint: {value_set}"
            )),
        );
        assert!(
            !reply.string("message").unwrap_or_default().contains(secret),
            "case {case:?}: a sensitive map's clause discloses no entry, got {:?}",
            reply.body
        );
        assert_nothing_created(case, &emulator, name).await;
    }

    // The other side of the rule: a value the shape admits is applied, and the shape declares
    // no ceiling, so a long one is admitted too.
    let accepted = create(
        &emulator,
        json!({
            "functionName": "environment-value-admitted",
            "revisionConfig": {
                "buildConfig": build_config("nodejs24.x", "demo-bucket", "app.zip", None),
                "serviceConfig": {
                    "executionRoleArn": role_arn("environment-value-admitted"),
                    "environmentVariables": { "GREETING": "h", "LONG": "x".repeat(4096) },
                },
            },
        }),
    )
    .await;
    assert_eq!(
        accepted.status, 202,
        "case an admitted value: expected 202, got {} with {:?}",
        accepted.status, accepted.body
    );
}

/// RULE, for a member that broke MORE THAN ONE constraint: the clauses of one member are
/// stated with its `@pattern` requirement FIRST and its other requirements after it — the
/// expression is the shape of the value and every other requirement is a bound on it — inside
/// the same counted envelope, which counts one validation error per clause.
///
/// The rows span what the ordering generalises over: which member carried the value and at
/// which depth, which expression it broke, and which `@length` bound it missed beside it (the
/// floor, at one character under it and far under it, and the ceiling).
#[tokio::test]
async fn a_member_that_breaks_two_constraints_states_the_pattern_clause_first() {
    let emulator = Emulator::new();
    // (case, the create body, the value, the member path, the published expression, the
    //  requirement stated after it)
    let rows: Vec<(&str, Value, String, &str, &str, String)> = vec![
        (
            "an execution role too short for its bound and off its expression",
            json!({
                "functionName": "order-role-arn",
                "revisionConfig": {
                    "buildConfig": build_config("nodejs24.x", "demo-bucket", "app.zip", None),
                    "serviceConfig": { "executionRoleArn": "arn:aws:iam::role/x" },
                },
            }),
            "arn:aws:iam::role/x".to_string(),
            "revisionConfig.serviceConfig.executionRoleArn",
            r"arn:(aws[a-z-]*):iam::[0-9]{12}:role/[a-zA-Z0-9+=,.@_/-]+",
            at_least(20),
        ),
        (
            "a KMS key ARN far under its bound and off its expression",
            json!({
                "functionName": "order-kms-key",
                "revisionConfig": {
                    "kmsKeyArn": "arn:aws:kms:k",
                    "buildConfig": build_config("nodejs24.x", "demo-bucket", "app.zip", None),
                    "serviceConfig": service_config("order-kms-key"),
                },
            }),
            "arn:aws:kms:k".to_string(),
            "revisionConfig.kmsKeyArn",
            r"arn:(aws[a-z-]*):kms:[a-z0-9-]+:[0-9]{12}:key/[a-z0-9-]+",
            at_least(20),
        ),
        (
            "a code bucket under its floor and off its expression",
            json!({
                "functionName": "order-bucket-floor",
                "revisionConfig": {
                    "buildConfig": build_config("nodejs24.x", "A", "app.zip", None),
                    "serviceConfig": service_config("order-bucket-floor"),
                },
            }),
            "A".to_string(),
            "revisionConfig.buildConfig.codeConfig.s3Object.bucket",
            r"([a-z0-9][a-z0-9\.\-]{1,61}[a-z0-9])",
            at_least(3),
        ),
        (
            "a code bucket past its ceiling and off its expression",
            json!({
                "functionName": "order-bucket-ceiling",
                "revisionConfig": {
                    "buildConfig": build_config("nodejs24.x", &"B".repeat(64), "app.zip", None),
                    "serviceConfig": service_config("order-bucket-ceiling"),
                },
            }),
            "B".repeat(64),
            "revisionConfig.buildConfig.codeConfig.s3Object.bucket",
            r"([a-z0-9][a-z0-9\.\-]{1,61}[a-z0-9])",
            at_most(63),
        ),
    ];
    for (case, body, value, member_path, published, bound) in rows {
        let reply = create(&emulator, body).await;
        let pattern = format!(
            "Value '{value}' at '{member_path}' failed to satisfy constraint: Member must \
             satisfy regular expression pattern: {published}"
        );
        let length = format!(
            "Value '{value}' at '{member_path}' failed to satisfy constraint: {bound}"
        );
        assert_refused(
            case,
            &reply,
            &format!("2 validation errors detected: {pattern}; {length}"),
        );
    }
}

/// The requirement a value shorter than a `@length` minimum earns.
fn at_least(min: usize) -> String {
    format!("Member must have length greater than or equal to {min}")
}

/// The requirement a value longer than a `@length` maximum earns.
fn at_most(max: usize) -> String {
    format!("Member must have length less than or equal to {max}")
}

/// RULE, for the member a client addresses a web function by: a `functionName` that is neither
/// a legal web function NAME — letters, digits, hyphens and underscores, never leading or
/// trailing a hyphen or an underscore, at most 64 characters — nor an ARN is refused with the
/// one sentence the service states for that class, echoing the value the request sent. A value
/// past the member's own modelled maximum is the BOUNDARY's refusal, which states the counted
/// clause and the whole value.
///
/// The rows span what the rule generalises over: which clause of the name rule the value
/// missed (the length limit at one past it and far past it, the alphabet, a leading and a
/// trailing hyphen and underscore) and which operation carried it — the create, and a read
/// that addresses a stored function by the same member.
#[tokio::test]
async fn a_function_name_that_is_neither_a_name_nor_an_arn_is_refused_alike() {
    let emulator = Emulator::new();
    let one_past_the_limit = "n".repeat(65);
    let far_past_the_limit = "n".repeat(128);
    let rows: Vec<(&str, &str)> = vec![
        ("one character past the 64-character name limit", &one_past_the_limit),
        ("far past that limit", &far_past_the_limit),
        ("a name carrying a dot", "has.dot"),
        ("a name carrying a colon", "has:colon"),
        ("a leading hyphen", "-leading-hyphen"),
        ("a trailing underscore", "trailing-underscore_"),
    ];
    for (case, name) in rows {
        let reply = create(
            &emulator,
            json!({ "functionName": name, "revisionConfig": revision_config("name-rule") }),
        )
        .await;
        assert_refused(
            case,
            &reply,
            &format!("Invalid function name or ARN '{name}'"),
        );
    }

    // The same sentence from an operation that ADDRESSES a function by that member: the value
    // is neither a name nor an ARN whichever call carried it.
    let read = emulator
        .send(
            "GET",
            &format!("/web-functions/{one_past_the_limit}"),
            REGION,
            None,
        )
        .await;
    assert_refused(
        "a read addressed by a name past the limit",
        &read,
        &format!("Invalid function name or ARN '{one_past_the_limit}'"),
    );

    // Past the member's own modelled maximum the BOUNDARY refuses it, with the counted clause
    // and the whole value — the length bound the model states, not the service's name limit.
    let past_the_modelled_maximum = "n".repeat(257);
    let reply = create(
        &emulator,
        json!({
            "functionName": past_the_modelled_maximum,
            "revisionConfig": revision_config("name-rule"),
        }),
    )
    .await;
    assert_refused(
        "one character past the modelled maximum",
        &reply,
        &too_long_clause(&past_the_modelled_maximum, "functionName", 256),
    );

    // The other side of the rule: a name of exactly the limit is accepted, which is what makes
    // the rows above "past" it.
    let at_the_limit = "n".repeat(64);
    let accepted = create(
        &emulator,
        json!({
            "functionName": at_the_limit,
            "revisionConfig": revision_config("name-rule"),
        }),
    )
    .await;
    assert_eq!(
        accepted.status, 202,
        "case a name of exactly the limit: expected 202, got {} with {:?}",
        accepted.status, accepted.body
    );
}
