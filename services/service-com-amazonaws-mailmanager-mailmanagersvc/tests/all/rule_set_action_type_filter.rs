// SPDX-License-Identifier: CC0-1.0

//! `ListRuleSets`' `Filter`, end to end over the wire.
//!
//! Every assertion here goes through the real request path — `MultiServiceRouter::dispatch`
//! with `awsJson1_0` bodies, `POST /` and `X-Amz-Target: MailManagerSvc.<Operation>` — so what
//! it pins is the emulator's HTTP behaviour, not an internal helper.
//!
//! RULE: a listing narrowed by a filter reports only the resources every filter entry admits,
//! and `CONTAINS_ACTION_TYPE` admits a rule set that carries at least one action of the kind
//! its value names, over all the rules of that set; a request carrying no filter reports every
//! rule set.
//!
//! The table spans what the rule generalises over: which action kind is named (one-word and
//! several-word `RuleAction` members alike), where in the set the matching action sits (the
//! only action of the only rule, one action of several, a later rule of several), a kind no
//! rule set carries, and a filter name the model does not declare.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_mailmanager_mailmanagersvc::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region the test signs for.
const REGION: &str = "eu-west-1";

/// One emulator holding one MailManager service on one shared engine.
struct Harness {
    router: MultiServiceRouter,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The signature itself is not under test here, and the fixed test credential below is
        // not this process's signing key.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// Call one operation and return `(http status, parsed body)`.
    async fn call(&self, operation: &str, body: Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("MailManagerSvc.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261021/{REGION}/ses/aws4_request, \
                     SignedHeaders=host;x-amz-target, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a valid HTTP request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            json!({})
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Create a rule set carrying `rules` and return its `RuleSetId`.
    async fn create_rule_set(&self, name: &str, rules: Value) -> String {
        let (status, out) = self
            .call(
                "CreateRuleSet",
                json!({ "RuleSetName": name, "Rules": rules }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {name:?}: CreateRuleSet must answer 200, got {status} {out:?}"
        );
        out["RuleSetId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {name:?}: CreateRuleSet returned no RuleSetId: {out:?}"))
            .to_string()
    }

    /// The names of the rule sets `ListRuleSets` reports for `filter`, failing the test on any
    /// refusal.
    async fn listed_names(&self, case: &str, filter: Option<Value>) -> Vec<String> {
        let mut body = json!({});
        if let Some(filter) = filter {
            body["Filter"] = filter;
        }
        let (status, out) = self.call("ListRuleSets", body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListRuleSets must answer 200, got {status} {out:?}"
        );
        let mut names: Vec<String> = out["RuleSets"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: RuleSets must be a list, got {out:?}"))
            .iter()
            .map(|entry| {
                entry["RuleSetName"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: an entry must carry its name, got {entry:?}")
                    })
                    .to_string()
            })
            .collect();
        names.sort();
        names
    }
}

/// A `Reply` action, whose `RoleArn`, `Engine` and `FromEmailAddress` the model makes
/// required.
fn reply_action() -> Value {
    json!({
        "Reply": {
            "RoleArn": "arn:aws:iam::123456789012:role/mail-manager-reply",
            "Engine": {
                "Lambda": {
                    "FunctionArn": "arn:aws:lambda:eu-west-1:123456789012:function:reply",
                },
            },
            "FromEmailAddress": "Example Support <support@example.com>",
        }
    })
}

/// A `WriteToS3` action, whose `RoleArn` and `S3Bucket` the model makes required: a
/// several-word `RuleAction` member name.
fn write_to_s3_action() -> Value {
    json!({
        "WriteToS3": {
            "RoleArn": "arn:aws:iam::123456789012:role/mail-manager-archive",
            "S3Bucket": "mail-manager-example",
        }
    })
}

/// The rule sets this suite fills the account with, each named by what it carries.
async fn rule_sets(harness: &Harness) {
    harness
        .create_rule_set("only.a.reply", json!([{ "Actions": [reply_action()] }]))
        .await;
    harness
        .create_rule_set(
            "a.reply.beside.other.actions",
            json!([{
                "Name": "mixed",
                "Actions": [{ "AddHeader": { "HeaderName": "X-Seen", "HeaderValue": "yes" } },
                            reply_action(),
                            { "Drop": {} }],
            }]),
        )
        .await;
    harness
        .create_rule_set(
            "a.later.rule.writes.to.s3",
            json!([
                { "Name": "first", "Actions": [{ "Drop": {} }] },
                { "Name": "second", "Actions": [write_to_s3_action()] },
            ]),
        )
        .await;
    harness
        .create_rule_set("only.a.drop", json!([{ "Actions": [{ "Drop": {} }] }]))
        .await;
    harness.create_rule_set("no.rules.at.all", json!([])).await;
}

/// A `RuleSetFilter` naming one filter and one value.
fn filter(name: &str, value: &str) -> Value {
    json!({ name: value })
}

/// Every rule set the account holds, by name.
fn every_rule_set() -> Vec<&'static str> {
    vec![
        "a.later.rule.writes.to.s3",
        "a.reply.beside.other.actions",
        "no.rules.at.all",
        "only.a.drop",
        "only.a.reply",
    ]
}

#[tokio::test]
async fn a_filtered_listing_reports_only_the_rule_sets_the_filter_admits() {
    let harness = Harness::new();
    rule_sets(&harness).await;

    /// One row: `(case, the filter to list with, the names expected)`.
    type Case = (&'static str, Option<Value>, Vec<&'static str>);

    let cases: Vec<Case> = vec![
        ("no filter at all reports every rule set", None, every_rule_set()),
        (
            "an empty filter narrows nothing",
            Some(json!({})),
            every_rule_set(),
        ),
        (
            "CONTAINS_ACTION_TYPE REPLY reports every set carrying a Reply action",
            Some(filter("CONTAINS_ACTION_TYPE", "REPLY")),
            vec!["a.reply.beside.other.actions", "only.a.reply"],
        ),
        (
            "CONTAINS_ACTION_TYPE DROP reports every set carrying a Drop action",
            Some(filter("CONTAINS_ACTION_TYPE", "DROP")),
            vec![
                "a.later.rule.writes.to.s3",
                "a.reply.beside.other.actions",
                "only.a.drop",
            ],
        ),
        (
            "CONTAINS_ACTION_TYPE WRITE_TO_S3 reads a later rule of the set",
            Some(filter("CONTAINS_ACTION_TYPE", "WRITE_TO_S3")),
            vec!["a.later.rule.writes.to.s3"],
        ),
        (
            "CONTAINS_ACTION_TYPE ADD_HEADER reads an action beside other actions",
            Some(filter("CONTAINS_ACTION_TYPE", "ADD_HEADER")),
            vec!["a.reply.beside.other.actions"],
        ),
        (
            "an action kind no rule set carries reports nothing",
            Some(filter("CONTAINS_ACTION_TYPE", "PUBLISH_TO_SNS")),
            vec![],
        ),
        (
            "a value naming no action kind at all reports nothing",
            Some(filter("CONTAINS_ACTION_TYPE", "NOT_AN_ACTION_TYPE")),
            vec![],
        ),
        (
            "a filter name the model does not declare reports nothing",
            Some(filter("CONTAINS_RULE_NAME", "mixed")),
            vec![],
        ),
    ];

    for (case, filter, expected) in cases {
        let listed = harness.listed_names(case, filter).await;
        assert_eq!(
            listed, expected,
            "case {case:?}: expected the rule sets {expected:?}, got {listed:?}"
        );
    }
}

#[tokio::test]
async fn a_filtered_listing_pages_over_the_rule_sets_it_admits() {
    let harness = Harness::new();
    // Three rule sets carry a Reply action and three do not, so a page of one walks only the
    // admitted ones and the token resumes among them.
    for index in 0..3 {
        harness
            .create_rule_set(
                &format!("replying-{index:02}"),
                json!([{ "Actions": [reply_action()] }]),
            )
            .await;
        harness
            .create_rule_set(
                &format!("dropping-{index:02}"),
                json!([{ "Actions": [{ "Drop": {} }] }]),
            )
            .await;
    }

    let mut walked: Vec<String> = Vec::new();
    let mut next_token: Option<String> = None;
    // Bounded by more pages than the account can answer, so a listing that never stops hands
    // the assertion below its answer instead of looping forever.
    for page in 0..8 {
        let mut body = json!({
            "PageSize": 1,
            "Filter": filter("CONTAINS_ACTION_TYPE", "REPLY"),
        });
        if let Some(token) = &next_token {
            body["NextToken"] = json!(token);
        }
        let (status, out) = harness.call("ListRuleSets", body).await;
        assert_eq!(
            status, 200,
            "page {page}: ListRuleSets must answer 200, got {status} {out:?}"
        );
        let names = out["RuleSets"]
            .as_array()
            .unwrap_or_else(|| panic!("page {page}: RuleSets must be a list, got {out:?}"));
        assert!(
            names.len() <= 1,
            "page {page}: a page of one must hold at most one rule set, got {out:?}"
        );
        walked.extend(names.iter().map(|entry| {
            entry["RuleSetName"]
                .as_str()
                .unwrap_or_else(|| panic!("page {page}: an entry must carry its name, got {entry:?}"))
                .to_string()
        }));
        next_token = out["NextToken"].as_str().map(str::to_string);
        if next_token.is_none() {
            break;
        }
    }

    walked.sort();
    assert_eq!(
        walked,
        vec!["replying-00", "replying-01", "replying-02"],
        "paging a filtered listing must walk every admitted rule set exactly once, got \
         {walked:?}"
    );
    assert!(
        next_token.is_none(),
        "the walk must end with no NextToken, got {next_token:?}"
    );
}
