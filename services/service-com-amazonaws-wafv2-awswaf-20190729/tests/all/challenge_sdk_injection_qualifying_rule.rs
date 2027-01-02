// SPDX-License-Identifier: CC0-1.0

//! What a web ACL has to CARRY to ask WAF for challenge SDK injection, end to end over the
//! wire.
//!
//! Two rules are asserted here, both stated by the member's own documentation
//! (`smithy_query(query="doc",shape="AssociationConfig",member="ChallengeJavascriptSdkInjection")`).
//!
//! 1. WHAT the web ACL must run: "your web ACL must also contain at least one of the
//!    following qualifying managed rule groups. WAF Bot Control qualifies only at the
//!    `TARGETED` inspection level, not at `COMMON`" — the Bot Control group at `TARGETED`,
//!    the account-takeover-prevention group, or the account-creation-fraud-prevention
//!    group — and "if you remove the last qualifying managed rule group from the web ACL, or
//!    lower the WAF Bot Control inspection level from `TARGETED` to `COMMON`, you must remove
//!    this setting in the same update. Otherwise, WAF rejects the update." A save that
//!    breaks it is refused with the modelled `WAFInvalidOperationException` (HTTP 400), whose
//!    message states the requirement, and stores nothing.
//! 2. WHERE it may be KEYED: "you can configure this setting only for CloudFront
//!    distributions, using the `CLOUDFRONT` map key. WAF rejects any other resource type, and
//!    the setting is not available for regional resources. To configure it, use the
//!    CloudFront scope" — two refusals, because the member states two things. The setting is
//!    not OFFERED in the regional namespace at all, so a regional save that supplies it asks
//!    for a field that does not exist there whichever resource type it keyed, and is refused
//!    with the modelled `WAFInvalidOperationException` (HTTP 400) whose sentence names the
//!    field the request supplied. In the namespace that does offer it, the setting is keyed
//!    by resource type like every `AssociationConfig` entry, so a key outside the coverage
//!    carries that coverage refusal: `WAFInvalidParameterException` with `Field`
//!    `SCOPE_VALUE`.
//!
//! A save is a whole-document write, so the first rule covers both ways a caller can break
//! it: turning the setting on while no group qualifies, and lowering the qualifying group's
//! inspection level — or dropping it — while the setting stays on. Both directions are rows
//! below, on the create and on the update, beside the saves that ARE served: the setting with
//! a qualifying group, a qualifying group without the setting, and the update that lowers the
//! level after turning the setting off.
//!
//! Every call goes through the same front door a real client uses (the `Waf` harness in
//! [`crate::web_acl_lifecycle`]), so what these tests observe is what an SDK observes.

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::ops::types::{
    ASSOCIATED_RESOURCE_TYPE_VALUES, INSPECTION_LEVEL_VALUES,
};

use crate::parameter_validation::error_message;
use crate::web_acl_lifecycle::{visibility, Waf};

/// The error type a save that cannot support the setting answers.
const INVALID_OPERATION: &str = "WAFInvalidOperationException";

/// The `InspectionLevel` that qualifies a web ACL for the injection.
const TARGETED: &str = "TARGETED";

/// A rule running the managed rule group `group` configured with `config`.
///
/// Such a rule RUNS a rule group, so it carries `OverrideAction` rather than `Action` ("you
/// can only use this for rule statements that reference a rule group, like
/// `RuleGroupReferenceStatement` and `ManagedRuleGroupStatement`", `OverrideAction`'s own
/// doc).
fn managed_group_rule(group: &str, config: Value) -> Value {
    json!({
        "Name": "managed-group",
        "Priority": 0,
        "Statement": {
            "ManagedRuleGroupStatement": {
                "VendorName": "AWS",
                "Name": group,
                "ManagedRuleGroupConfigs": [config],
            }
        },
        "OverrideAction": { "None": {} },
        "VisibilityConfig": visibility("managed-group"),
    })
}

/// A rule running the Bot Control managed rule group at `inspection_level`.
fn bot_control_rule(inspection_level: &str) -> Value {
    managed_group_rule(
        "AWSManagedRulesBotControlRuleSet",
        json!({
            "AWSManagedRulesBotControlRuleSet": { "InspectionLevel": inspection_level }
        }),
    )
}

/// A rule that runs NO rule group, for a web ACL whose rules inspect something else.
fn plain_rule() -> Value {
    json!({
        "Name": "block-path",
        "Priority": 1,
        "Statement": {
            "ByteMatchStatement": {
                "SearchString": crate::web_acl_lifecycle::base64_of("admin"),
                "FieldToMatch": { "UriPath": {} },
                "TextTransformations": [{ "Priority": 0, "Type": "NONE" }],
                "PositionalConstraint": "CONTAINS",
            }
        },
        "Action": { "Block": {} },
        "VisibilityConfig": visibility("block-path"),
    })
}

/// The injection setting keyed for `resource_type`.
fn injection_for(resource_type: &str) -> Value {
    json!({ "ChallengeJavascriptSdkInjection": { resource_type: {} } })
}

/// The injection setting keyed for the one resource type it may name.
fn injection() -> Value {
    injection_for("CLOUDFRONT")
}

/// A `CreateWebACL`/`UpdateWebACL` body for `name` in `scope`, carrying `rules` and, where
/// it is given, `association_config`.
fn save_body_in(
    name: &str,
    scope: &str,
    rules: Value,
    association_config: Option<Value>,
) -> Value {
    let mut body = json!({
        "Name": name,
        "Scope": scope,
        "DefaultAction": { "Allow": {} },
        "VisibilityConfig": visibility(name),
        "Rules": rules,
    });
    if let Some(association_config) = association_config {
        body["AssociationConfig"] = association_config;
    }
    body
}

/// [`save_body_in`] for the global namespace, the one the setting may be configured in.
fn save_body(name: &str, rules: Value, association_config: Option<Value>) -> Value {
    save_body_in(name, "CLOUDFRONT", rules, association_config)
}

/// The refusal must state the requirement: it begins by naming the setting and what it
/// requires, and ends with the other way a caller breaks it.
fn assert_states_the_requirement(body: &Value, case: &str) {
    let message = error_message(body);
    assert!(
        message.starts_with("ChallengeJavascriptSdkInjection requires at least one qualifying"),
        "case {case:?}: the refusal must name the setting and what it requires, got \
         {message:?}"
    );
    assert!(
        message.ends_with("lowering its InspectionLevel."),
        "case {case:?}: the refusal must name the other way the requirement is broken, got \
         {message:?}"
    );
}

/// RULE: a CREATE that asks for the injection is served only when the same document carries
/// one of the qualifying managed rule groups — asserted over every `InspectionLevel` the
/// model declares, over each of the three groups the member's doc lists, over a document
/// whose rules run no rule group at all, and over one carrying no rule at all.
#[tokio::test]
async fn a_create_asking_for_the_injection_needs_a_qualifying_rule() {
    // (case, the rules the save carries, whether a group qualifies the web ACL)
    let mut rows: Vec<(String, Value, bool)> = vec![
        ("no rule at all".to_string(), json!([]), false),
        (
            "a rule that runs no rule group".to_string(),
            json!([plain_rule()]),
            false,
        ),
        (
            "the account-takeover-prevention group".to_string(),
            json!([managed_group_rule(
                "AWSManagedRulesATPRuleSet",
                json!({ "AWSManagedRulesATPRuleSet": { "LoginPath": "/login" } }),
            )]),
            true,
        ),
        (
            "the account-creation-fraud-prevention group".to_string(),
            json!([managed_group_rule(
                "AWSManagedRulesACFPRuleSet",
                json!({
                    "AWSManagedRulesACFPRuleSet": {
                        "CreationPath": "/signup",
                        "RegistrationPagePath": "/register",
                        "RequestInspection": {
                            "PayloadType": "JSON",
                            "UsernameField": { "Identifier": "/user" },
                            "PasswordField": { "Identifier": "/password" },
                        },
                    }
                }),
            )]),
            true,
        ),
    ];
    // Every level the model declares, so the one that qualifies is told from the one that
    // does not by the table rather than by a single row.
    for level in INSPECTION_LEVEL_VALUES {
        rows.push((
            format!("Bot Control at InspectionLevel {level}"),
            json!([bot_control_rule(level)]),
            *level == TARGETED,
        ));
        rows.push((
            format!("Bot Control at InspectionLevel {level} beside another rule"),
            json!([bot_control_rule(level), plain_rule()]),
            *level == TARGETED,
        ));
    }

    for (index, (case, rules, qualifies)) in rows.into_iter().enumerate() {
        let waf = Waf::new();
        let name = format!("injection-acl-{index}");
        let (status, answered) = waf
            .call("CreateWebACL", save_body(&name, rules, Some(injection())))
            .await;
        assert_eq!(
            status == 200,
            qualifies,
            "case {case:?}: expected the create to be {}, got status {status} and body \
             {answered}",
            if qualifies { "served" } else { "refused" }
        );
        if qualifies {
            // The setting is stored and read back, so what the save was served for is what
            // the web ACL carries.
            let id = answered["Summary"]["Id"].as_str().unwrap_or_default();
            let read = waf
                .ok(
                    "GetWebACL",
                    json!({ "Name": &name, "Scope": "CLOUDFRONT", "Id": id }),
                )
                .await;
            assert_eq!(
                read["WebACL"]["AssociationConfig"],
                injection(),
                "case {case:?}: the setting must read back as it was saved, got {read}"
            );
            continue;
        }
        assert_eq!(
            answered["__type"].as_str().unwrap_or_default(),
            INVALID_OPERATION,
            "case {case:?}: expected {INVALID_OPERATION}, got {answered}"
        );
        assert_states_the_requirement(&answered, &case);
        // Nothing was stored: no listing shows the name the refused create asked for.
        let listed = waf
            .ok("ListWebACLs", json!({ "Scope": "CLOUDFRONT" }))
            .await;
        assert_eq!(
            listed["WebACLs"],
            json!([]),
            "case {case:?}: a refused create must store no web ACL, got {listed}"
        );
    }
}

/// RULE: a web ACL that asks for NOTHING is served whatever its rules are, so what the rows
/// above are refused for is the setting and not the rule list.
#[tokio::test]
async fn a_save_that_asks_for_no_injection_needs_no_qualifying_rule() {
    for (index, (case, rules)) in [
        ("no rule at all", json!([])),
        ("a rule that runs no rule group", json!([plain_rule()])),
        ("Bot Control at COMMON", json!([bot_control_rule("COMMON")])),
        ("Bot Control at TARGETED", json!([bot_control_rule(TARGETED)])),
    ]
    .into_iter()
    .enumerate()
    {
        let waf = Waf::new();
        let name = format!("no-injection-acl-{index}");
        let (status, answered) = waf
            .call("CreateWebACL", save_body(&name, rules, None))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a save asking for no injection must be served, got status \
             {status} and body {answered}"
        );
    }
}

/// RULE, the other direction: with the setting in place, LOWERING the qualifying rule's
/// inspection level — or dropping the rule — is refused, and the refused update leaves both
/// the setting and the inspection level exactly as they were. Turning the setting off in the
/// same write is what makes the lowering served.
#[tokio::test]
async fn lowering_the_qualifying_rule_while_the_setting_stands_is_refused() {
    let name = "injection-lowered-acl";

    // (case, the rules the update carries)
    for (index, (case, rules)) in [
        ("lowering Bot Control to COMMON", json!([bot_control_rule("COMMON")])),
        ("dropping the qualifying rule", json!([plain_rule()])),
        ("dropping every rule", json!([])),
    ]
    .into_iter()
    .enumerate()
    {
        let waf = Waf::new();
        let created = waf
            .ok(
                "CreateWebACL",
                save_body(name, json!([bot_control_rule(TARGETED)]), Some(injection())),
            )
            .await;
        let id = created["Summary"]["Id"].as_str().expect("Summary.Id").to_string();
        let lock = created["Summary"]["LockToken"]
            .as_str()
            .expect("Summary.LockToken")
            .to_string();

        let mut update = save_body(name, rules.clone(), Some(injection()));
        update["Id"] = json!(&id);
        update["LockToken"] = json!(&lock);
        let (status, answered) = waf.call("UpdateWebACL", update).await;
        assert_eq!(
            status, 400,
            "case {case:?} ({index}): the update must be refused, got status {status} and \
             body {answered}"
        );
        assert_eq!(
            answered["__type"].as_str().unwrap_or_default(),
            INVALID_OPERATION,
            "case {case:?}: expected {INVALID_OPERATION}, got {answered}"
        );
        assert_states_the_requirement(&answered, case);
        assert!(
            answered["NextLockToken"].is_null(),
            "case {case:?}: a refused update hands back no lock token, got {answered}"
        );

        // Both the setting and the inspection level are as they were, and the lock token
        // did not rotate.
        let read = waf
            .ok(
                "GetWebACL",
                json!({ "Name": name, "Scope": "CLOUDFRONT", "Id": &id }),
            )
            .await;
        assert_eq!(
            read["WebACL"]["AssociationConfig"],
            injection(),
            "case {case:?}: a refused update must leave the setting, got {read}"
        );
        assert_eq!(
            read["WebACL"]["Rules"][0]["Statement"]["ManagedRuleGroupStatement"]
                ["ManagedRuleGroupConfigs"][0]["AWSManagedRulesBotControlRuleSet"]
                ["InspectionLevel"],
            json!(TARGETED),
            "case {case:?}: a refused update must leave the inspection level, got {read}"
        );
        assert_eq!(
            read["LockToken"].as_str(),
            Some(lock.as_str()),
            "case {case:?}: a refused update must not rotate the lock token, got {read}"
        );

        // The same lowering, with the setting turned off in the same write, IS served: the
        // precondition is about the document being saved, not about the rule alone.
        let mut lowered = save_body(name, rules, None);
        lowered["Id"] = json!(&id);
        lowered["LockToken"] = json!(&lock);
        let (status, answered) = waf.call("UpdateWebACL", lowered).await;
        assert_eq!(
            status, 200,
            "case {case:?}: lowering the level with the setting off must be served, got \
             status {status} and body {answered}"
        );
    }
}

/// The sentence a save that supplies a field its namespace does not offer is refused with:
/// fixed text end to end, stated about the request and naming neither the field nor the
/// feature it belongs to.
const UNAVAILABLE_FIELD_SENTENCE: &str =
    "Your request contains fields that belong to a feature you are not allowed to use.";

/// The refusal of a field the namespace does not offer must state exactly that sentence,
/// with nothing of the request spliced into it.
fn assert_states_the_unavailable_field_sentence(body: &Value, case: &str) {
    let message = error_message(body);
    assert_eq!(
        message, UNAVAILABLE_FIELD_SENTENCE,
        "case {case:?}: expected {UNAVAILABLE_FIELD_SENTENCE:?}, got {message:?}"
    );
}

/// RULE, the other reading of the setting: the regional namespace does not OFFER it at all —
/// "the setting is not available for regional resources. To configure it, use the CloudFront
/// scope" — so a regional save that supplies it is refused for the field it asked for,
/// whichever resource type it keyed and whatever the web ACL's rules are; within the
/// namespace that does offer it, it may be keyed only for the one global resource type, which
/// is the coverage refusal every `AssociationConfig` entry outside its scope earns
/// (`WAFInvalidParameterException` with `Field` `SCOPE_VALUE` and the `Scope` the request
/// wrote as `Parameter`).
///
/// The rows span the whole `AssociatedResourceType` vocabulary in both namespaces, each save
/// carrying a qualifying group so the only thing a row can be refused for is where the
/// setting was keyed.
#[tokio::test]
async fn the_injection_setting_is_keyed_only_for_a_cloudfront_distribution() {
    for (index, resource_type) in ASSOCIATED_RESOURCE_TYPE_VALUES.iter().enumerate() {
        for scope in ["CLOUDFRONT", "REGIONAL"] {
            let waf = Waf::new();
            let name = format!("injection-scope-acl-{index}-{scope}");
            let case = format!("{scope} web ACL, injection keyed {resource_type}");
            let served = scope == "CLOUDFRONT" && *resource_type == "CLOUDFRONT";
            // The namespace decides WHETHER the field may be supplied at all; the key
            // decides whether a supplied one is keyed within the coverage.
            let offered = scope == "CLOUDFRONT";
            let (status, answered) = waf
                .call(
                    "CreateWebACL",
                    save_body_in(
                        &name,
                        scope,
                        json!([bot_control_rule(TARGETED)]),
                        Some(injection_for(resource_type)),
                    ),
                )
                .await;
            assert_eq!(
                status == 200,
                served,
                "case {case:?}: expected the create to be {}, got status {status} and body \
                 {answered}",
                if served { "served" } else { "refused" }
            );
            if served {
                continue;
            }
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with {answered}"
            );
            if offered {
                assert_eq!(
                    (
                        answered["__type"].as_str().unwrap_or_default(),
                        answered["Field"].as_str(),
                        answered["Parameter"].as_str(),
                    ),
                    (
                        "WAFInvalidParameterException",
                        Some("SCOPE_VALUE"),
                        Some(scope),
                    ),
                    "case {case:?}: expected the scope reported under SCOPE_VALUE, got \
                     {answered}"
                );
            } else {
                assert_eq!(
                    answered["__type"].as_str().unwrap_or_default(),
                    INVALID_OPERATION,
                    "case {case:?}: expected {INVALID_OPERATION}, got {answered}"
                );
                assert_states_the_unavailable_field_sentence(&answered, &case);
            }
            // Nothing was stored.
            let listed = waf.ok("ListWebACLs", json!({ "Scope": scope })).await;
            assert_eq!(
                listed["WebACLs"],
                json!([]),
                "case {case:?}: a refused create must store no web ACL, got {listed}"
            );
        }
    }
}

/// RULE, over the UPDATE of a stored regional web ACL: the same field the namespace does not
/// offer earns the same refusal there, and the refused update leaves the stored document
/// exactly as it was — no `AssociationConfig`, the qualifying rule's inspection level
/// untouched and the lock token unrotated.
///
/// The rows span the resource-type keys the map can name, so the verdict follows the
/// namespace rather than the key.
#[tokio::test]
async fn an_update_cannot_supply_the_injection_setting_on_a_regional_web_acl() {
    for (index, resource_type) in ASSOCIATED_RESOURCE_TYPE_VALUES.iter().enumerate() {
        let waf = Waf::new();
        let name = format!("injection-regional-update-{index}");
        let case = format!("REGIONAL web ACL updated with the injection keyed {resource_type}");
        let created = waf
            .ok(
                "CreateWebACL",
                save_body_in(&name, "REGIONAL", json!([bot_control_rule(TARGETED)]), None),
            )
            .await;
        let id = created["Summary"]["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create must answer an Id"))
            .to_string();
        let lock = created["Summary"]["LockToken"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create must answer a LockToken"))
            .to_string();

        let mut update = save_body_in(
            &name,
            "REGIONAL",
            json!([bot_control_rule(TARGETED)]),
            Some(injection_for(resource_type)),
        );
        update["Id"] = json!(&id);
        update["LockToken"] = json!(&lock);
        let (status, answered) = waf.call("UpdateWebACL", update).await;
        assert_eq!(
            status, 400,
            "case {case:?}: the update must be refused, got status {status} and body {answered}"
        );
        assert_eq!(
            answered["__type"].as_str().unwrap_or_default(),
            INVALID_OPERATION,
            "case {case:?}: expected {INVALID_OPERATION}, got {answered}"
        );
        assert_states_the_unavailable_field_sentence(&answered, &case);
        assert!(
            answered["NextLockToken"].is_null(),
            "case {case:?}: a refused update hands back no lock token, got {answered}"
        );

        let read = waf
            .ok(
                "GetWebACL",
                json!({ "Name": &name, "Scope": "REGIONAL", "Id": &id }),
            )
            .await;
        assert!(
            read["WebACL"]["AssociationConfig"].is_null(),
            "case {case:?}: a refused update must store no AssociationConfig, got {read}"
        );
        assert_eq!(
            read["WebACL"]["Rules"][0]["Statement"]["ManagedRuleGroupStatement"]
                ["ManagedRuleGroupConfigs"][0]["AWSManagedRulesBotControlRuleSet"]
                ["InspectionLevel"],
            json!(TARGETED),
            "case {case:?}: a refused update must leave the inspection level, got {read}"
        );
        assert_eq!(
            read["LockToken"].as_str(),
            Some(lock.as_str()),
            "case {case:?}: a refused update must not rotate the lock token, got {read}"
        );
    }
}
