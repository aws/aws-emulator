// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack of the four `AWS::WAFv2::*` ENTITY types deploys, and every value it
//! publishes for them is a value AWS WAF really holds.
//!
//! Two rules meet here, both about what a resource type's declaration and its return values
//! MEAN:
//!
//! * **a property a resource type declares as a list of plain values reaches the owning API in
//!   the shape that API's own member has.** `AWS::WAFv2::RegexPatternSet` declares
//!   `RegularExpressionList` as the list of the expressions themselves, where
//!   `CreateRegexPatternSet$RegularExpressionList` is a list of `Regex` — a structure whose
//!   single member `RegexString` is "the string representing the regular expression" — so a
//!   declared pattern is wrapped on the way out and `GetRegexPatternSet` reports it under that
//!   member. A deployment that forwarded the bare strings is refused by that service, which
//!   fails the resource and rolls the whole stack back, taking every entity declared beside it
//!   with it.
//! * **every return value a type publishes resolves to the value the service that owns the
//!   resource holds for it.** A web ACL publishes the `Capacity` its rules cost and the
//!   `LabelNamespace` its rules' labels carry, and a rule group that namespace: values no
//!   declaration states and no create answers — the capacity is DERIVED from the rules AWS WAF
//!   stored, and the namespace is built from the account, the kind of entity and its name — so
//!   an `Fn::GetAtt` over them resolves to nothing unless the deployment reads them back off
//!   that service.
//!
//! Several crates have to agree for either to hold (CloudFormation makes the calls and AWS WAF
//! stores the entities, prices the rules and resolves each reference), so the suite lives here:
//! a crate-local test can only ever see one side of it.
//!
//! The rows differ along what the rules generalise over: the `Scope` the entities live in
//! (`REGIONAL` and `CLOUDFRONT`), how many patterns the set declares and what those expressions
//! are, and whether the names are declared or generated. Every expected value is computed from
//! what the row declares, from the account every ARN this emulator mints carries and from the
//! owning service's OWN read — never from the answer being checked.

use serde_json::{json, Value};

// The CloudFormation awsQuery calls, the settle poll and the output readers this crate writes
// ONCE, and the WAFv2 wire its sibling suite publishes: a suite that copies them drifts from the
// others, and every copy of an async call is another copy of its state machine in the router's
// one test binary.
use crate::cloudformation_completed_stack_output_values::{
    cloudformation, completed_stack, output_entries, settled_status, ACCOUNT,
};
use crate::cloudformation_wafv2_logging_configuration_stack::{
    emulator, error_shape, wafv2, NONEXISTENT_ITEM,
};
use crate::query_wire::outputs_of;

/// The logical ids every row's template declares its four resources under.
const REGEX_SET: &str = "RegexSet";
const IP_SET: &str = "IPSet";
const RULE_GROUP: &str = "RuleGroup";
const WEB_ACL: &str = "WebACL";

/// One row: a stack of the four entity kinds, the web ACL referencing the other three.
struct Row {
    /// What the row is, named in every assertion.
    case: &'static str,
    /// The stack and the names the declaration gives the entities.
    stack: &'static str,
    names: fn(&'static str) -> String,
    /// The namespace the entities live in (`Scope`).
    scope: &'static str,
    /// The expressions the regex pattern set declares, as a template declares them: the
    /// expressions THEMSELVES.
    patterns: &'static [&'static str],
    /// The addresses the IP set lists.
    addresses: &'static [&'static str],
}

/// The names the rows give their entities: `<stack>-<logical id>`, so every expected value is
/// computed from the declaration.
fn declared_name(logical_id: &'static str) -> String {
    format!("xsvc-wafv2-returns-{}", logical_id.to_lowercase())
}

fn edge_name(logical_id: &'static str) -> String {
    format!("xsvc-wafv2-edge-{}", logical_id.to_lowercase())
}

const ROWS: &[Row] = &[
    Row {
        case: "four REGIONAL entities, the set declaring one expression",
        stack: "xsvc-wafv2-returns-regional",
        names: declared_name,
        scope: "REGIONAL",
        patterns: &["^/blocked$"],
        addresses: &["203.0.113.0/24"],
    },
    Row {
        case: "four CLOUDFRONT entities, the set declaring several expressions",
        stack: "xsvc-wafv2-returns-cloudfront",
        names: edge_name,
        scope: "CLOUDFRONT",
        patterns: &["^/admin", r"\.php$", "[0-9]{3,5}"],
        addresses: &["198.51.100.7/32", "203.0.113.4/32"],
    },
];

/// The `VisibilityConfig` every web ACL, rule group and rule of either requires.
fn visibility(metric: &str) -> Value {
    json!({
        "SampledRequestsEnabled": false,
        "CloudWatchMetricsEnabled": false,
        "MetricName": metric,
    })
}

/// The template the row deploys: the three referenced entities, the web ACL whose rules name
/// the rule group and the IP set by the ARNs AWS WAF minted for them, and the rule group whose
/// own rule names the regex pattern set the same way.
fn template(row: &Row) -> String {
    let name = row.names;
    let group_metric = name(RULE_GROUP).replace('-', "");
    let acl_metric = name(WEB_ACL).replace('-', "");
    json!({
        "Resources": {
            REGEX_SET: {
                "Type": "AWS::WAFv2::RegexPatternSet",
                "Properties": {
                    "Name": name(REGEX_SET),
                    "Scope": row.scope,
                    "RegularExpressionList": row.patterns,
                    "Tags": [{ "Key": "suite", "Value": "return-values" }],
                },
            },
            IP_SET: {
                "Type": "AWS::WAFv2::IPSet",
                "Properties": {
                    "Name": name(IP_SET),
                    "Scope": row.scope,
                    "IPAddressVersion": "IPV4",
                    "Addresses": row.addresses,
                },
            },
            RULE_GROUP: {
                "Type": "AWS::WAFv2::RuleGroup",
                "Properties": {
                    "Name": name(RULE_GROUP),
                    "Scope": row.scope,
                    "Capacity": 500,
                    "VisibilityConfig": visibility(&group_metric),
                    "Rules": [{
                        "Name": "MatchesAPattern",
                        "Priority": 1,
                        "Action": { "Count": {} },
                        "VisibilityConfig": visibility("matchesAPattern"),
                        "Statement": { "RegexPatternSetReferenceStatement": {
                            "Arn": { "Fn::GetAtt": [REGEX_SET, "Arn"] },
                            "FieldToMatch": { "UriPath": {} },
                            "TextTransformations": [{ "Priority": 0, "Type": "NONE" }],
                        }},
                    }],
                },
            },
            WEB_ACL: {
                "Type": "AWS::WAFv2::WebACL",
                "Properties": {
                    "Name": name(WEB_ACL),
                    "Scope": row.scope,
                    "DefaultAction": { "Allow": {} },
                    "VisibilityConfig": visibility(&acl_metric),
                    "Rules": [
                        {
                            "Name": "TheGroup",
                            "Priority": 1,
                            "OverrideAction": { "None": {} },
                            "VisibilityConfig": visibility("theGroup"),
                            "Statement": { "RuleGroupReferenceStatement": {
                                "Arn": { "Fn::GetAtt": [RULE_GROUP, "Arn"] },
                            }},
                        },
                        {
                            "Name": "TheAddresses",
                            "Priority": 2,
                            "Action": { "Block": {} },
                            "VisibilityConfig": visibility("theAddresses"),
                            "Statement": { "IPSetReferenceStatement": {
                                "Arn": { "Fn::GetAtt": [IP_SET, "Arn"] },
                            }},
                        },
                    ],
                },
            },
        },
        "Outputs": {
            "RegexSetRef": { "Value": { "Ref": REGEX_SET } },
            "RegexSetArn": { "Value": { "Fn::GetAtt": [REGEX_SET, "Arn"] } },
            "RegexSetId": { "Value": { "Fn::GetAtt": [REGEX_SET, "Id"] } },
            "IPSetRef": { "Value": { "Ref": IP_SET } },
            "IPSetArn": { "Value": { "Fn::GetAtt": [IP_SET, "Arn"] } },
            "IPSetId": { "Value": { "Fn::GetAtt": [IP_SET, "Id"] } },
            "RuleGroupRef": { "Value": { "Ref": RULE_GROUP } },
            "RuleGroupArn": { "Value": { "Fn::GetAtt": [RULE_GROUP, "Arn"] } },
            "RuleGroupId": { "Value": { "Fn::GetAtt": [RULE_GROUP, "Id"] } },
            "RuleGroupLabelNamespace": {
                "Value": { "Fn::GetAtt": [RULE_GROUP, "LabelNamespace"] },
            },
            "WebACLRef": { "Value": { "Ref": WEB_ACL } },
            "WebACLArn": { "Value": { "Fn::GetAtt": [WEB_ACL, "Arn"] } },
            "WebACLId": { "Value": { "Fn::GetAtt": [WEB_ACL, "Id"] } },
            "WebACLCapacity": { "Value": { "Fn::GetAtt": [WEB_ACL, "Capacity"] } },
            "WebACLLabelNamespace": { "Value": { "Fn::GetAtt": [WEB_ACL, "LabelNamespace"] } },
        },
    })
    .to_string()
}

/// The label namespace AWS WAF specifies for every label a rule of one entity adds:
/// `awswaf:<account ID>:<kind>:<entity name>:` (`WebACL$LabelNamespace` is "awswaf:<account
/// ID>:webacl:<web ACL name>:" and `RuleGroup$LabelNamespace` the same with its own kind).
fn label_namespace(kind: &str, name: &str) -> String {
    format!("awswaf:{ACCOUNT}:{kind}:{name}:")
}

/// Every row: the stack reaches `CREATE_COMPLETE` with every output carrying its value, AWS WAF
/// reports the pattern set's expressions under the member its API declares, the published
/// `Capacity` and `LabelNamespace` are the values that service holds, and deleting the stack
/// takes all four entities away.
#[tokio::test]
async fn a_stack_of_wafv2_entities_publishes_what_waf_holds() {
    for row in ROWS {
        let case = row.case;
        let name = row.names;
        let router = emulator();

        // Before the pattern list reached the API in the shape its member has, this create was
        // refused and the whole stack rolled back.
        let deployed = completed_stack(&router, case, row.stack, &template(row), &[]).await;

        // Every output a completed stack reports carries its value, so a client can build
        // {OutputKey: OutputValue} over the whole list.
        let valueless: Vec<String> = output_entries(&deployed)
            .into_iter()
            .filter(|(_, value)| value.is_none())
            .map(|(key, _)| key.unwrap_or_default())
            .collect();
        assert!(
            valueless.is_empty(),
            "case {case:?}: expected every published return value to resolve, got none for \
             {valueless:?} in {deployed}"
        );
        let outputs = outputs_of(&deployed);
        let output = |key: &str| {
            outputs
                .get(key)
                .cloned()
                .unwrap_or_else(|| panic!("case {case:?}: no {key} output in {deployed}"))
        };

        // The pattern set holds the expressions the template declared, each under the member
        // the API's own `Regex` structure has.
        let (status, answered) = wafv2(
            &router,
            "GetRegexPatternSet",
            &json!({
                "Name": name(REGEX_SET),
                "Scope": row.scope,
                "Id": output("RegexSetId"),
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetRegexPatternSet for the deployed set to answer 200, got \
             {status} with {answered}"
        );
        let expected: Vec<Value> = row
            .patterns
            .iter()
            .map(|expression| json!({ "RegexString": expression }))
            .collect();
        assert_eq!(
            answered
                .pointer("/RegexPatternSet/RegularExpressionList")
                .cloned(),
            Some(Value::Array(expected)),
            "case {case:?}: expected the declared expressions as Regex members, got {answered}"
        );

        // The namespaces are the ones AWS WAF specifies for the entities, which the stack
        // publishes and that service reports alike.
        for (logical_id, kind, published) in [
            (RULE_GROUP, "rulegroup", "RuleGroupLabelNamespace"),
            (WEB_ACL, "webacl", "WebACLLabelNamespace"),
        ] {
            assert_eq!(
                output(published),
                label_namespace(kind, &name(logical_id)),
                "case {case:?}: expected the published {published} to be the namespace WAF \
                 specifies for {logical_id}"
            );
        }

        // ...and the capacity is the one that service prices the web ACL's rules at, read back
        // from the web ACL itself rather than computed here.
        let (status, held) = wafv2(
            &router,
            "GetWebACL",
            &json!({
                "Name": name(WEB_ACL),
                "Scope": row.scope,
                "Id": output("WebACLId"),
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetWebACL for the deployed web ACL to answer 200, got \
             {status} with {held}"
        );
        let priced = held
            .pointer("/WebACL/Capacity")
            .and_then(Value::as_i64)
            .unwrap_or_default();
        assert!(
            priced > 0 && output("WebACLCapacity") == priced.to_string(),
            "case {case:?}: expected the published WebACLCapacity to be the capacity WAF prices \
             the rules at ({priced}), got {:?}",
            output("WebACLCapacity")
        );
        assert_eq!(
            held.pointer("/WebACL/LabelNamespace").and_then(Value::as_str),
            Some(label_namespace("webacl", &name(WEB_ACL)).as_str()),
            "case {case:?}: expected WAF to report the same namespace it published, got {held}"
        );

        // Deleting the stack deletes every entity it created: each read answers that service's
        // own not-found class.
        let deleted = cloudformation(&router, "DeleteStack", &[("StackName", row.stack)]).await;
        assert_eq!(
            deleted.status,
            200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {} with {:?}",
            deleted.status,
            deleted.text()
        );
        let (settled, body) = settled_status(&router, row.stack).await;
        assert!(
            settled.is_empty() || settled == "DELETE_COMPLETE",
            "case {case:?}: expected the stack to settle at DELETE_COMPLETE, got {settled:?} \
             with {body}"
        );
        for (logical_id, get, id_output) in [
            (REGEX_SET, "GetRegexPatternSet", "RegexSetId"),
            (IP_SET, "GetIPSet", "IPSetId"),
            (RULE_GROUP, "GetRuleGroup", "RuleGroupId"),
            (WEB_ACL, "GetWebACL", "WebACLId"),
        ] {
            let (status, answered) = wafv2(
                &router,
                get,
                &json!({
                    "Name": name(logical_id),
                    "Scope": row.scope,
                    "Id": output(id_output),
                }),
            )
            .await;
            assert_eq!(
                (status, error_shape(&answered).as_str()),
                (400, NONEXISTENT_ITEM),
                "case {case:?}: expected {get} to report {logical_id} gone with the stack, got \
                 {status} with {answered}"
            );
        }
    }
}
