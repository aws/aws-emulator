// SPDX-License-Identifier: CC0-1.0

//! Every kind of resource this store persists, addressed in BOTH spellings its modelled
//! ARN admits, end to end over the wire: `CreatePricingRule` / `CreatePricingPlan` /
//! `CreateBillingGroup` / `CreateCustomLineItem`, then that kind's own update and its own
//! listing.
//!
//! RULE: a resource of this service is one record keyed by its full ARN, and every
//! request member typed as that kind's ARN accepts either the full ARN or the bare
//! resource id the pattern allows beside it — so both spellings address the very same
//! stored record, a write made under one is read back under the other, and neither
//! spelling ever mints a second record
//! (`smithy_query(query="shape",shape="BillingGroupArn,PricingPlanArn,PricingRuleArn,CustomLineItemArn")`:
//! each pattern makes the `arn:aws...:<type>/` prefix optional).
//!
//! The rows differ along what the rule generalises over: the resource kind (and so the
//! map addressed and the normaliser consulted), the spelling the request names it in
//! (bare id / full ARN), and whether the request that names it is a write (the kind's
//! update) or a read (the kind's listing filtered by ARN).

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_billingconductor_awsbillingconductor::{
    ComAmazonawsBillingconductorAwsbillingconductorState as BillingConductorState, EmulatedService,
};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

/// An AWS-managed pricing plan every billing group here computes with: the
/// `PricingPlanFullArn` pattern enumerates it, so a billing group needs no plan of this
/// account and the plan rows stay the only plans this store holds
/// (`smithy_query(query="shape",shape="PricingPlanFullArn")`).
const MANAGED_PRICING_PLAN: &str = "arn:aws:billingconductor::aws:pricingplan/BasicPricingPlan";

/// A live emulator holding only this service, with the emulated account designated the
/// organization's payer account — Billing Conductor's control plane is authorized for the
/// payer account alone, so a designated payer is what makes this surface reachable.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        engine
            .state::<BillingConductorState>()
            .lock()
            .payer_account_id = Some(::engine::emulator_account_id().to_string());
        let mut router = MultiServiceRouter::new();
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// Send a JSON body to one of this service's routes and return the status and the
    /// parsed body. The method matters: the two update routes of the pricing surface are
    /// `PUT` (`OPERATIONS.md`, "UpdatePricingPlan" / "UpdatePricingRule").
    async fn send(&self, method: &str, path: &str, body: &Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method(method)
            .uri(format!(
                "https://billingconductor.us-east-1.amazonaws.com{path}"
            ))
            .header("host", "billingconductor.us-east-1.amazonaws.com")
            .header("content-type", "application/json")
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 \
                 Credential=AKIDEXAMPLE/20260101/us-east-1/billingconductor/aws4_request, \
                 SignedHeaders=host, Signature=00",
            )
            .body(Bytes::from(
                serde_json::to_vec(body).expect("serialize the request body"),
            ))
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    async fn post(&self, path: &str, body: &Value) -> (u16, Value) {
        self.send("POST", path, body).await
    }

    /// `CreateBillingGroup` billing no accounts: the group every row needs, either as the
    /// subject itself or as the group a custom line item applies to.
    async fn create_group(&self, case: &str, name: &str) -> String {
        let (status, body) = self
            .post(
                "/create-billing-group",
                &json!({
                    "Name": name,
                    "AccountGrouping": { "LinkedAccountIds": [] },
                    "ComputationPreference": { "PricingPlanArn": MANAGED_PRICING_PLAN },
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: setup CreateBillingGroup expected 200, got {status} with {body}"
        );
        arn_of(&body, case)
    }

    /// Create the subject of one row through that kind's own create, and answer the full
    /// ARN it was minted under. `group` is the billing group a custom line item applies
    /// to, and the subject itself when the kind under test IS the billing group.
    async fn create_subject(&self, kind: &Kind, case: &str, group: &str) -> String {
        let (path, body) = match kind.label {
            "billing group" => return group.to_string(),
            "pricing plan" => ("/create-pricing-plan", json!({ "Name": kind.subject_name })),
            "pricing rule" => (
                "/create-pricing-rule",
                json!({
                    "Name": kind.subject_name,
                    "Scope": "GLOBAL",
                    "Type": "MARKUP",
                    "ModifierPercentage": 1.0,
                }),
            ),
            _ => (
                "/create-custom-line-item",
                json!({
                    "Name": kind.subject_name,
                    "Description": "the subject of this row",
                    "BillingGroupArn": group,
                    "ChargeDetails": { "Type": "FEE", "Flat": { "ChargeValue": 1.0 } },
                }),
            ),
        };
        let (status, created) = self.post(path, &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: setup {path} expected 200, got {status} with {created}"
        );
        arn_of(&created, case)
    }

    /// Every record of `kind` this store reports, as (Arn, Description) pairs, for the
    /// `Filters` the row asks with (an empty filter selects every record of the kind).
    async fn listed(&self, kind: &Kind, case: &str, filters: Value) -> Vec<(String, String)> {
        let body = if filters.as_object().is_some_and(|f| f.is_empty()) {
            json!({})
        } else {
            json!({ "Filters": filters })
        };
        let (status, listed) = self.post(kind.list_path, &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the {} listing to be served, got {status} with {listed}",
            kind.label
        );
        listed[kind.items]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|element| {
                (
                    element["Arn"].as_str().unwrap_or_default().to_string(),
                    element["Description"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                )
            })
            .collect()
    }
}

/// The `Arn` a create answers with.
fn arn_of(body: &Value, case: &str) -> String {
    body["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected the created Arn, got {body}"))
        .to_string()
}

/// The bare resource id inside a full ARN: the last segment of its resource part, which
/// is the other spelling each of these patterns admits.
fn bare_id(arn: &str) -> String {
    arn.rsplit('/').next().unwrap_or(arn).to_string()
}

/// One kind of record this store persists: the name its subject carries, the update that
/// writes it, and the listing that reads it back.
struct Kind {
    label: &'static str,
    subject_name: &'static str,
    update_method: &'static str,
    update_path: &'static str,
    list_path: &'static str,
    items: &'static str,
}

/// The four kinds — one per map this store keys by full ARN, and one per ARN normaliser
/// the state module documents.
const KINDS: [Kind; 4] = [
    Kind {
        label: "pricing rule",
        subject_name: "SpellingRule",
        update_method: "PUT",
        update_path: "/update-pricing-rule",
        list_path: "/list-pricing-rules",
        items: "PricingRules",
    },
    Kind {
        label: "pricing plan",
        subject_name: "SpellingPlan",
        update_method: "PUT",
        update_path: "/update-pricing-plan",
        list_path: "/list-pricing-plans",
        items: "PricingPlans",
    },
    Kind {
        label: "billing group",
        subject_name: "SpellingGroup",
        update_method: "POST",
        update_path: "/update-billing-group",
        list_path: "/list-billing-groups",
        items: "BillingGroups",
    },
    Kind {
        label: "custom line item",
        subject_name: "SpellingItem",
        update_method: "POST",
        update_path: "/update-custom-line-item",
        list_path: "/list-custom-line-items",
        items: "CustomLineItems",
    },
];

/// RULE: for every kind, the bare id and the full ARN name ONE record — a read filtered
/// by either spelling reports the record under its full ARN, an update addressed by
/// either spelling lands on that same record, and the kind's listing still holds exactly
/// one record of it afterwards.
#[tokio::test]
async fn both_spellings_of_every_kind_address_one_record() {
    for kind in &KINDS {
        for (row, spelling) in ["bare id", "full ARN"].iter().enumerate() {
            let case = format!("{} addressed by {spelling}", kind.label);
            let emulator = Emulator::new();
            let group = emulator.create_group(&case, "SpellingGroup").await;
            let subject = emulator.create_subject(kind, &case, &group).await;
            let named = match *spelling {
                "bare id" => bare_id(&subject),
                _ => subject.clone(),
            };

            // A read addressed by this spelling reports the one record, under its full ARN.
            let selected = emulator
                .listed(kind, &case, json!({ "Arns": [named.clone()] }))
                .await;
            assert_eq!(
                selected.len(),
                1,
                "case {case:?}: expected exactly the one record selected by {named:?}, got \
                 {selected:?}"
            );
            assert_eq!(
                selected[0].0, subject,
                "case {case:?}: expected the record to be reported under its full ARN, got {:?}",
                selected[0].0
            );

            // A write addressed by this spelling lands on that same record.
            let description = format!("written under the {spelling} at row {row}");
            let (status, updated) = emulator
                .send(
                    kind.update_method,
                    kind.update_path,
                    &json!({ "Arn": named, "Description": description }),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the update to be served, got {status} with {updated}"
            );
            assert_eq!(
                updated["Arn"].as_str(),
                Some(subject.as_str()),
                "case {case:?}: expected the update to answer for the record stored under the \
                 full ARN, got {updated}"
            );

            // And the store holds ONE record of the kind, carrying that write.
            let all = emulator.listed(kind, &case, json!({})).await;
            assert_eq!(
                all,
                vec![(subject.clone(), description.clone())],
                "case {case:?}: expected one record of this kind carrying the write, got {all:?}"
            );
        }
    }
}

/// RULE through the create whose ARN member names ANOTHER record: a custom line item is
/// created into the one billing group either spelling names, so items created under both
/// spellings of the same group are reported as items of that group under either spelling
/// of the filter.
#[tokio::test]
async fn a_custom_line_item_is_created_into_the_group_either_spelling_names() {
    let case = "custom line items created under both spellings of one billing group";
    let emulator = Emulator::new();
    let group = emulator.create_group(case, "SpellingGroup").await;
    let id = bare_id(&group);

    for (name, named_group) in [("ByFullArn", group.clone()), ("ById", id.clone())] {
        let (status, created) = emulator
            .post(
                "/create-custom-line-item",
                &json!({
                    "Name": name,
                    "Description": "an item of the one group",
                    "BillingGroupArn": named_group,
                    "ChargeDetails": { "Type": "FEE", "Flat": { "ChargeValue": 1.0 } },
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the item {name:?} to be created, got {status} with {created}"
        );
    }

    for spelling in [group.clone(), id.clone()] {
        let (status, listed) = emulator
            .post(
                "/list-custom-line-items",
                &json!({ "Filters": { "BillingGroups": [spelling.clone()] } }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the item listing to be served, got {status} with {listed}"
        );
        let mut reported: Vec<(String, String)> = listed["CustomLineItems"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|element| {
                (
                    element["Name"].as_str().unwrap_or_default().to_string(),
                    element["BillingGroupArn"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                )
            })
            .collect();
        reported.sort();
        assert_eq!(
            reported,
            vec![
                ("ByFullArn".to_string(), group.clone()),
                ("ById".to_string(), group.clone()),
            ],
            "case {case:?}: expected both items of the group reported for the filter \
             {spelling:?}, each under the group's full ARN, got {reported:?}"
        );
    }
}
