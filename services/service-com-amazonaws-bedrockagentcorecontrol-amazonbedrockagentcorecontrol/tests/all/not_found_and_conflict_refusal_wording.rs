// SPDX-License-Identifier: CC0-1.0

//! The sentences this control plane refuses an absent resource, a taken name, a missing
//! required body member and a resource it will not modify with, end to end over HTTP.
//!
//! Every test drives the service the way the router does: an `http::Request` through
//! [`MultiServiceRouter::dispatch`], so the wire protocol (`restJson1`), the boundary
//! constraint walk and the handlers are all exercised against the one shared engine.
//!
//! THE RULES UNDER TEST, one per test below. An HTTP status, an error code and an error
//! message are each a requirement of the error class, so each rule is pinned on a SET of
//! inputs rather than on one:
//!
//! 1. a route that resolves a `tokenVaultId` reports a vault this account does not hold in
//!    the token vault family's own fixed sentence, whichever route asked;
//! 2. a route that resolves a `datasetVersion` reports a version the dataset never
//!    published by naming BOTH the version the request asked for and the dataset it asked
//!    inside, whichever route asked;
//! 3. a create whose `harnessName` the account already holds is the modelled conflict
//!    carrying the harness family's own fixed sentence, which quotes no name;
//! 4. a route addressing a resource NESTED under a parent resolves the parent first, so a
//!    parent this account does not hold is the resource reported missing;
//! 5. a body member the service requires beyond what the model marks `@required` is judged
//!    before the resource the path names is resolved, and its absence is the modelled 400
//!    naming the member and the operation;
//! 6. an identifier in the branch of its pattern reserved for a resource the SERVICE
//!    provides names a resource that exists and may not be modified, so a request that
//!    would modify it is the modelled 400 rather than a report that the id names nothing.
//!
//! Sources: `smithy_query(query="operation",operation="GetTokenVault,SetTokenVaultCMK,\
//! GetDataset,ListDatasetExamples,DeleteDataset,CreateHarness,UpdatePaymentConnector,\
//! DeletePaymentConnector,UpdateConfigurationBundle,UpdateEvaluator,DeleteEvaluator")` for
//! the routes, their labels and the errors each models; the id and version shapes the rows
//! span are named on the rows themselves. The model states no message text for any of
//! these, so each wording is the recorded one.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region every request here is signed for.
const REGION: &str = "us-east-1";

/// A role ARN inside `RoleArn`'s pattern `^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$`.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/AgentCoreRole";

/// A `DatasetSchemaType` value (`smithy_query shape=DatasetSchemaType`).
const SCHEMA_TYPE: &str = "AGENTCORE_EVALUATION_PREDEFINED_V1";

/// How long a poll waits for a transition the clock owes before giving up. Generous: it
/// bounds a transition the emulator makes in seconds, so a loaded host still passes.
const POLL_DEADLINE: Duration = Duration::from_secs(120);

/// How long a poll waits between looks. Never asserted on: every poll waits for the
/// CONDITION.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// One answer: the HTTP status, the error code `restJson1` puts in `__type`, and the body.
struct Answer {
    status: u16,
    code: String,
    body: Value,
}

impl Answer {
    fn message(&self) -> String {
        text(&self.body, "message")
    }
}

fn text(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// This service over one shared engine, which is how `core/router/src/lib.rs` mounts it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::default();
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// One `restJson1` request of this service, signed for [`REGION`].
    async fn call(&self, method: &str, uri: &str, body: Option<&Value>) -> Answer {
        let payload = body.map_or_else(Bytes::new, |value| {
            Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
        });
        let mut request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
                     aws4_request, SignedHeaders=host, Signature=abc"
                ),
            )
            .header("host", "bedrock-agentcore-control.us-east-1.amazonaws.com");
        if body.is_some() {
            request = request.header("content-type", "application/json");
        }
        let request = request.body(payload).expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body: Value = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        Answer {
            status,
            code: body
                .get("__type")
                .and_then(Value::as_str)
                .unwrap_or("<no __type>")
                .rsplit('#')
                .next()
                .unwrap_or_default()
                .to_string(),
            body,
        }
    }
}

/// Assert one refusal: the status, the error code and the whole message, naming the case and
/// what was actually answered.
fn assert_refusal(case: &str, answer: &Answer, status: u16, code: &str, message: &str) {
    assert_eq!(
        (answer.status, answer.code.as_str()),
        (status, code),
        "case {case:?}: expected HTTP {status} {code}, got {} {:?} with {}",
        answer.status,
        answer.code,
        answer.body
    );
    assert_eq!(
        answer.message(),
        message,
        "case {case:?}: expected {message:?}, got {:?}",
        answer.message()
    );
}

/// RULE 1: a `tokenVaultId` this account holds no vault under is the modelled 404 in the
/// token vault family's own fixed sentence, which quotes no identifier — so the read of a
/// vault and the re-key of one cannot report the same gap in two sentences.
///
/// The rows differ along the shape of the id, inside `TokenVaultIdType` (`len 1..64`,
/// `^[a-zA-Z0-9\-_]+$`) so each reaches the handler rather than the boundary walk: both
/// published length bounds, the admitted separators, the default vault's name in another
/// case, and an id that only looks like the default one.
#[tokio::test]
async fn a_token_vault_nothing_holds_is_refused_in_the_familys_own_sentence() {
    let emulator = Emulator::new();

    // A KMS configuration the set carries, so only the vault lookup can refuse it.
    let configuration = json!({"keyType": "ServiceManagedKey"});

    // (case, the tokenVaultId the request names)
    let rows: [(&str, String); 5] = [
        ("an id at the published minimum length", "z".to_string()),
        ("an id at the published maximum length", "v".repeat(64)),
        (
            "an id carrying the admitted separators",
            "other-token_vault".to_string(),
        ),
        ("the default vault's name in another case", "DEFAULT".to_string()),
        (
            "an id that only looks like the default one",
            "default2".to_string(),
        ),
    ];

    for (case, token_vault_id) in rows {
        let read = emulator
            .call(
                "POST",
                "/identities/get-token-vault",
                Some(&json!({"tokenVaultId": token_vault_id})),
            )
            .await;
        assert_refusal(
            &format!("{case} (GetTokenVault)"),
            &read,
            404,
            "ResourceNotFoundException",
            "Token Vault not found",
        );

        let rekeyed = emulator
            .call(
                "POST",
                "/identities/set-token-vault-cmk",
                Some(&json!({
                    "tokenVaultId": token_vault_id,
                    "kmsConfiguration": configuration.clone(),
                })),
            )
            .await;
        assert_refusal(
            &format!("{case} (SetTokenVaultCMK)"),
            &rekeyed,
            404,
            "ResourceNotFoundException",
            "Token Vault not found",
        );
    }

    // The vault this account DOES hold is still served, so the rows above refuse a gap
    // rather than everything.
    let held = emulator
        .call("POST", "/identities/get-token-vault", Some(&json!({})))
        .await;
    assert_eq!(
        (held.status, text(&held.body, "tokenVaultId").as_str()),
        (200, "default"),
        "case \"the vault the account holds\": it must still be served, got {} ({})",
        held.status,
        held.body
    );
}

/// RULE 2: a `datasetVersion` the dataset never published is the modelled 404 naming the
/// version the request asked for and the dataset it asked inside, on every route that
/// resolves a version.
///
/// The rows differ along the version asked for — inside `DatasetVersion`'s own pattern
/// `^(DRAFT|[0-9]+)$`, so each reaches the handler — from the first number a publication
/// would mint to the largest a 32-bit count admits, and along WHICH dataset is asked, so a
/// sentence that dropped either value could not pass. The three routes are the read of a
/// dataset, the listing of a version's examples and the delete of one version.
#[tokio::test]
async fn a_dataset_version_that_was_never_published_names_the_version_and_the_dataset() {
    let emulator = Emulator::new();

    // Two datasets, so the sentence has to carry the dataset the request named.
    let mut datasets = Vec::new();
    for name in ["first_set", "second_set"] {
        let created = emulator
            .call(
                "POST",
                "/datasets",
                Some(&json!({
                    "datasetName": name,
                    "schemaType": SCHEMA_TYPE,
                    "source": {"inlineExamples": {"examples": [
                        {"scenario_id": "scenario-0", "input": "turn 0"}
                    ]}},
                })),
            )
            .await;
        assert_eq!(
            created.status, 202,
            "setup {name:?}: CreateDataset must succeed, got {} ({})",
            created.status, created.body
        );
        datasets.push(text(&created.body, "datasetId"));
    }

    // Neither dataset has published a version, so every number names one it does not hold.
    let versions = ["1", "2", "9", "4294967295"];

    for dataset_id in &datasets {
        for version in versions {
            let expected = format!("Dataset version {version} not found for datasetId={dataset_id}");

            // (the operation, its request)
            let calls: [(&str, &str, String, Option<Value>); 3] = [
                (
                    "GetDataset",
                    "GET",
                    format!("/datasets/{dataset_id}?datasetVersion={version}"),
                    None,
                ),
                (
                    "ListDatasetExamples",
                    "POST",
                    format!("/datasets/{dataset_id}/examples/list"),
                    Some(json!({"datasetVersion": version})),
                ),
                (
                    "DeleteDataset",
                    "DELETE",
                    format!("/datasets/{dataset_id}?datasetVersion={version}"),
                    None,
                ),
            ];

            for (operation, method, uri, body) in calls {
                let refused = emulator.call(method, &uri, body.as_ref()).await;
                assert_refusal(
                    &format!("version {version} of {dataset_id} ({operation})"),
                    &refused,
                    404,
                    "ResourceNotFoundException",
                    &expected,
                );
            }
        }
    }

    // The working copy of each dataset is still there, so the refusals above removed and
    // reported nothing of their own.
    for dataset_id in &datasets {
        let read = emulator
            .call("GET", &format!("/datasets/{dataset_id}"), None)
            .await;
        assert_eq!(
            (read.status, text(&read.body, "datasetId").as_str()),
            (200, dataset_id.as_str()),
            "case \"the dataset the refusals addressed\": it must still read back, got {} ({})",
            read.status,
            read.body
        );
    }
}

/// RULE 3: a `harnessName` this account already holds is the modelled 409 carrying the
/// harness family's own fixed sentence — a harness IS an agent, and the sentence quotes no
/// name, so the refusal is the same for every name already taken and discloses nothing about
/// the harness that holds it.
///
/// The rows differ along the name the collision is on, across `HarnessName`'s pattern
/// `^[a-zA-Z][a-zA-Z0-9_]{0,39}$`: the shortest name it admits, an underscore stem, a
/// mixed-case name with digits and the longest name it admits.
#[tokio::test]
async fn a_duplicate_harness_name_is_refused_in_the_agents_own_sentence() {
    let emulator = Emulator::new();

    const TAKEN: &str = "An agent with the specified name already exists. Use a different name \
                         and try again.";

    // (case, the harnessName)
    let rows: [(&str, String); 4] = [
        ("the shortest name the pattern admits", "h".to_string()),
        ("a name whose stem carries an underscore", "my_harness".to_string()),
        ("a mixed-case name with digits", "Report42".to_string()),
        (
            "the longest name the pattern admits (40 characters)",
            format!("n{}", "x".repeat(39)),
        ),
    ];

    for (case, harness_name) in rows {
        let body = json!({"harnessName": harness_name, "executionRoleArn": ROLE_ARN});
        let created = emulator.call("POST", "/harnesses", Some(&body)).await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: the first create of the name must succeed, got {} ({})",
            created.status, created.body
        );
        let minted = created.body["harness"]["harnessId"]
            .as_str()
            .unwrap_or_default()
            .to_string();

        let refused = emulator.call("POST", "/harnesses", Some(&body)).await;
        assert_refusal(case, &refused, 409, "ConflictException", TAKEN);
        assert!(
            // A one or two character name can occur inside the fixed sentence's own words
            // by coincidence, so the echo check is made on the names that cannot.
            harness_name.len() < 3 || !refused.message().contains(&harness_name),
            "case {case:?}: the sentence is fixed, so it cannot quote the requested name, got \
             {:?}",
            refused.message()
        );
        assert!(
            !minted.is_empty() && !refused.message().contains(&minted),
            "case {case:?}: the refusal must disclose nothing about the harness already \
             holding the name, got {:?} against {minted:?}",
            refused.message()
        );
    }
}

/// RULE 4: a route addressing a payment connector — nested under the manager that holds it —
/// resolves the MANAGER first, so a `paymentManagerId` this account holds no manager under is
/// the resource reported missing, under the label this surface names that parent by. Once the
/// manager is there, the connector it does not hold is the one reported, scoped by the pair.
///
/// The rows differ along the operation that mutates the connector (`PATCH` and `DELETE`, the
/// two the model leaves without `@readonly`) and along the shape of the absent
/// `paymentManagerId`, inside `PaymentManagerId` (`len 12..211`,
/// `^([0-9a-z][-]?){1,100}-[0-9a-z]{10}$`): the shortest it admits, an all-digit stem,
/// interior hyphens and the longest stem its `{1,100}` repetition admits.
#[tokio::test]
async fn a_write_of_a_connector_under_a_manager_nothing_holds_names_the_manager() {
    let emulator = Emulator::new();

    // A manager this account DOES hold, so the control rows below reach the connector.
    let created = emulator
        .call(
            "POST",
            "/payments/managers",
            Some(&json!({
                "name": "parentfirst",
                "authorizerType": "AWS_IAM",
                "roleArn": ROLE_ARN,
            })),
        )
        .await;
    assert_eq!(
        created.status, 202,
        "setup: CreatePaymentManager must succeed, got {} ({})",
        created.status, created.body
    );
    let manager_id = text(&created.body, "paymentManagerId");

    // A connector id inside `PaymentConnectorId` that nothing created.
    let connector_id = "nosuchconnector-0123456789";

    let longest_manager = format!("{}-0123456789", "m".repeat(100));
    // (case, the absent paymentManagerId)
    let absent_managers: [(&str, String); 4] = [
        ("the shortest manager id the model admits", "a-0123456789".to_string()),
        (
            "a manager id whose stem is all digits",
            "90210manager-0123456789".to_string(),
        ),
        (
            "a manager id carrying interior hyphens",
            "ab-cd-ef-0123456789".to_string(),
        ),
        ("the longest manager stem the pattern admits", longest_manager),
    ];

    // (the operation, its method, the body it carries)
    let writes: [(&str, &str, Option<Value>); 2] = [
        (
            "UpdatePaymentConnector",
            "PATCH",
            Some(json!({"description": "never applied"})),
        ),
        ("DeletePaymentConnector", "DELETE", None),
    ];

    for (case, absent_manager) in &absent_managers {
        for (operation, method, body) in &writes {
            let refused = emulator
                .call(
                    method,
                    &format!("/payments/managers/{absent_manager}/connectors/{connector_id}"),
                    body.as_ref(),
                )
                .await;
            assert_refusal(
                &format!("{case} ({operation})"),
                &refused,
                404,
                "ResourceNotFoundException",
                &format!("Payment manager not found: managerId={absent_manager}"),
            );
        }
    }

    // The other half of the rule: with the manager there, the connector it does not hold is
    // the resource reported missing, scoped by the pair the path addressed it by.
    for (operation, method, body) in &writes {
        let refused = emulator
            .call(
                method,
                &format!("/payments/managers/{manager_id}/connectors/{connector_id}"),
                body.as_ref(),
            )
            .await;
        assert_refusal(
            &format!("a connector the manager does not hold ({operation})"),
            &refused,
            404,
            "ResourceNotFoundException",
            &format!(
                "Payment connector not found: connectorId={connector_id}, \
                 managerId={manager_id}"
            ),
        );
    }
}

/// RULE 5: `components` is required on every commit of a configuration bundle, and the
/// member is judged BEFORE the `bundleId` the path carries is resolved — a caller who left
/// the member out is told about the member, not about a bundle that is not there.
///
/// The rows differ along the bundle addressed (one this account holds and one it does not,
/// which is what pins the ordering) and along what else the body carries (the required
/// members alone, a description, a rename, a branch) — none of which makes the commit
/// servable without the components. The control rows then commit WITH the member, including
/// the empty map, so the refusal is about the member being absent rather than about its
/// value.
#[tokio::test]
async fn a_commit_with_no_components_is_refused_before_the_bundle_is_resolved() {
    let emulator = Emulator::new();

    let created = emulator
        .call(
            "POST",
            "/configuration-bundles/create",
            Some(&json!({
                "bundleName": "componentsRequired",
                "components": {"agent": {"configuration": {"model": "a-model"}}},
                "commitMessage": "initial import",
            })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "setup: CreateConfigurationBundle must succeed, got {} ({})",
        created.status, created.body
    );
    let bundle_id = text(&created.body, "bundleId");
    let version_id = text(&created.body, "versionId");

    // An id inside `ConfigurationBundleId`'s pattern that no create ever minted.
    let absent_bundle = "absentBundle-abcdefghij";

    // (case, the bundleId addressed, the members the body carries beyond parentVersionIds
    //  and commitMessage)
    let rows: [(&str, &str, Value); 6] = [
        (
            "the required members alone, on a bundle this account holds",
            bundle_id.as_str(),
            json!({}),
        ),
        (
            "the required members alone, on a bundleId no bundle holds",
            absent_bundle,
            json!({}),
        ),
        (
            "a description, on a bundle this account holds",
            bundle_id.as_str(),
            json!({"description": "never committed"}),
        ),
        (
            "a rename, on a bundleId no bundle holds",
            absent_bundle,
            json!({"bundleName": "neverRenamed"}),
        ),
        (
            "a branch, on a bundle this account holds",
            bundle_id.as_str(),
            json!({"branchName": "team/experiment-1"}),
        ),
        (
            "a description and a rename, on a bundleId no bundle holds",
            absent_bundle,
            json!({"description": "never committed", "bundleName": "neverRenamed"}),
        ),
    ];

    for (case, addressed, extra) in rows {
        let mut body = json!({
            "parentVersionIds": [version_id.clone()],
            "commitMessage": "no components",
        });
        for (member, value) in extra.as_object().expect("the row's members are an object") {
            body[member] = value.clone();
        }
        let refused = emulator
            .call(
                "PUT",
                &format!("/configuration-bundles/{addressed}"),
                Some(&body),
            )
            .await;
        assert_refusal(
            case,
            &refused,
            400,
            "ValidationException",
            "components field is required for UpdateConfigurationBundle",
        );
    }

    // The other half of the rule: the same commits WITH the member are served, and the
    // bundle still carries the version its create left — nothing above was committed.
    let latest = emulator
        .call("GET", &format!("/configuration-bundles/{bundle_id}"), None)
        .await;
    assert_eq!(
        (latest.status, text(&latest.body, "versionId").as_str()),
        (200, version_id.as_str()),
        "case \"after the refusals\": a refused commit commits nothing, got {} ({})",
        latest.status,
        latest.body
    );

    // (case, the components the commit carries)
    let committed: [(&str, Value); 2] = [
        (
            "a commit carrying components",
            json!({"agent": {"configuration": {"model": "another-model"}}}),
        ),
        ("a commit carrying the empty map", json!({})),
    ];
    let mut parent = version_id;
    for (case, components) in committed {
        let answered = emulator
            .call(
                "PUT",
                &format!("/configuration-bundles/{bundle_id}"),
                Some(&json!({
                    "parentVersionIds": [parent.clone()],
                    "commitMessage": "with components",
                    "components": components.clone(),
                })),
            )
            .await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: expected HTTP 200 from UpdateConfigurationBundle, got {} ({})",
            answered.status, answered.body
        );
        parent = text(&answered.body, "versionId");

        let read = emulator
            .call("GET", &format!("/configuration-bundles/{bundle_id}"), None)
            .await;
        assert_eq!(
            (read.status, &read.body["components"]),
            (200, &components),
            "case {case:?}: the committed components must read back, got {} ({})",
            read.status,
            read.body
        );
    }
}

/// RULE 6: an `evaluatorId` in `EvaluatorId`'s built-in branch
/// (`^(Builtin\.[a-zA-Z0-9._-]+|…)$`) names an evaluator the SERVICE provides — one a read
/// reports as locked for modification, and which "cannot be deleted" — so a request that
/// would modify it is the modelled 400 for what it asked, not a report that the id names
/// nothing.
///
/// The rows differ along the built-in id, across every character the branch admits after the
/// prefix (a bare name, a dotted one, a hyphen, an underscore, a digit): the refusal does not
/// depend on which built-in evaluator was named, because none of them is this account's to
/// change. The control rows then show an id in the CUSTOM branch that nothing holds is still
/// the modelled 404, and that an evaluator this account created takes the change.
#[tokio::test]
async fn a_built_in_evaluator_cannot_be_modified() {
    let emulator = Emulator::new();

    // (case, the evaluatorId the path carries)
    let builtins: [(&str, &str); 5] = [
        ("a built-in evaluator named in the model's own example", "Builtin.Helpfulness"),
        ("another published built-in evaluator", "Builtin.Correctness"),
        ("a dotted built-in name", "Builtin.Faithfulness.v2"),
        ("a built-in name carrying a hyphen and an underscore", "Builtin.Tool_Use-v1"),
        ("a built-in name carrying a digit", "Builtin.Rubric9"),
    ];

    // (the operation, its method, the body it carries, the modification its sentence names)
    let modifications: [(&str, &str, Option<Value>, &str); 2] = [
        (
            "UpdateEvaluator",
            "PUT",
            Some(json!({"description": "never applied"})),
            "update",
        ),
        ("DeleteEvaluator", "DELETE", None, "deletion"),
    ];

    for (case, evaluator_id) in builtins {
        for (operation, method, body, modification) in &modifications {
            let refused = emulator
                .call(method, &format!("/evaluators/{evaluator_id}"), body.as_ref())
                .await;
            assert_refusal(
                &format!("{case} ({operation})"),
                &refused,
                400,
                "ValidationException",
                &format!("Built-in evaluator {modification} is not allowed"),
            );
        }
    }

    // An id in the CUSTOM branch that this account holds nothing under is still the modelled
    // 404: the built-in refusal belongs to the ids the service's own evaluators carry.
    for (operation, method, body, _) in &modifications {
        let refused = emulator
            .call(
                method,
                "/evaluators/noSuchEvaluator-abcdefghij",
                body.as_ref(),
            )
            .await;
        assert_refusal(
            &format!("a custom id nothing holds ({operation})"),
            &refused,
            404,
            "ResourceNotFoundException",
            "Evaluator does not exist",
        );
    }

    // And an evaluator this account DID create takes the change, so the rows above refuse
    // the service's own evaluators rather than every modification.
    let created = emulator
        .call(
            "POST",
            "/evaluators/create",
            Some(&json!({
                "evaluatorName": "customJudge",
                "evaluatorConfig": {"derived": {
                    "baseEvaluatorId": "Builtin.Correctness",
                    "modelConfig": {"responsesEvaluatorModelConfig": {
                        "modelId": "openai.gpt-4",
                        "maxOutputTokens": 256,
                        "temperature": 0.5,
                        "topP": 0.75,
                        "reasoning": {"effort": "low"}
                    }}
                }},
                "level": "TRACE",
            })),
        )
        .await;
    assert_eq!(
        created.status, 202,
        "setup: CreateEvaluator must succeed, got {} ({})",
        created.status, created.body
    );
    let evaluator_id = text(&created.body, "evaluatorId");
    let updated = emulator
        .call(
            "PUT",
            &format!("/evaluators/{evaluator_id}"),
            Some(&json!({"description": "the change this account may make"})),
        )
        .await;
    assert_eq!(
        updated.status, 202,
        "case \"an evaluator this account created\": the change must be accepted, got {} ({})",
        updated.status, updated.body
    );

    // The change reads back once the clock has settled the evaluator again, so the accepted
    // update really wrote. Waits for the CONDITION, bounded by a generous deadline.
    let started = Instant::now();
    loop {
        let read = emulator
            .call("GET", &format!("/evaluators/{evaluator_id}"), None)
            .await;
        if text(&read.body, "description") == "the change this account may make" {
            break;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case \"an evaluator this account created\": the change never read back, last \
             answer {} ({})",
            read.status,
            read.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
