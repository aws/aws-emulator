// SPDX-License-Identifier: CC0-1.0

//! Whether the ROLE a topic-rule action names lets the rules engine make that action's API
//! call.
//!
//! A rule's action does not reach its target as whoever created the rule: each action names
//! "the ARN of the IAM role that grants access to" its target, and AWS IoT acts AS that role,
//! so an action whose role may not make the call is an action that delivers nothing. The
//! engine therefore asks this before it performs one ([`super::rules_engine`]).
//!
//! The pieces, each held in exactly one place:
//!
//! 1. **who** — the role the action names, resolved against the IAM store in the SAME shared
//!    engine, so the record is the one `CreateRole` wrote;
//! 2. **whether this service may assume it at all** — the role's trust document, read through
//!    [`::service_common::iam_trust_policy`];
//! 3. **what the role may do** — the identity-based documents the IAM store holds for it (its
//!    inline policies and the default version of each managed policy attached to it), read
//!    through IAM's own [`principal_policies`](IamState::principal_policies) accessor, plus
//!    the permissions boundary that caps them
//!    ([`permissions_boundary_document`](IamState::permissions_boundary_document));
//! 4. **the decision** — [`::service_common::iam_authorization`], the tree's ONE evaluation of
//!    policy documents against a request, so this service and every other one handed the same
//!    documents decide alike. How the documents combine — an attachment whose document this
//!    account does not hold grants something unreadable, so it withholds a refusal without
//!    overturning an explicit `Deny`, and the boundary caps rather than grants — is read the
//!    way IAM's own authorizer reads it.
//!
//! This reading is a service's own because [`::service_common`] cannot hold it: the IAM
//! store's type lives in the IAM service's crate, which depends on `service_common` itself.
//! Only the DECISION is shared, which is the part two services must not answer differently.
//!
//! Nothing is barred on evidence this emulator does not have. Each of these shows nothing
//! about the role and lets the action go ahead: an engine carrying no IAM store, a role ARN
//! the store holds no role for (it may belong to another account), and a role carrying an
//! attachment whose document this account does not hold — an AWS-managed policy might be the
//! very one that carries the grant.
//!
//! The first of those pieces is also asked BEFORE a rule is stored at all
//! ([`unassumable_action_role`]): a role this service may not assume is a rule that could
//! never deliver anything, so the write naming one is refused with the role it named
//! ([`cannot_assume_role_message`]) instead of being accepted and left silently dropping every
//! message.

use ::service_common::iam_authorization::{self as iam, Decision};

use crate::ops::types::{Action, TopicRulePayload};

/// The IAM store a rule action's `roleArn` is resolved against.
///
/// It is the IAM service's OWN state struct, reached through the SAME shared engine this
/// service's store lives in, so an action is judged against the very records IAM's handlers
/// wrote rather than a second copy of them.
pub type IamState =
    ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ComAmazonawsIamAwsidentitymanagementv20100508State;

/// The IAM store in the SAME shared engine. `None` is a deployment with no IAM to ask, which
/// is evidence of nothing.
pub fn iam_state<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<IamState>> {
    ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::service_state(engine)
}

/// Whether the role `role_arn` BARS the rules engine from performing `action` on `resource`.
///
/// The trust document first: a role this service cannot assume never reaches its permissions.
/// Then the documents in force, capped by the permissions boundary — "a permissions boundary
/// sets the maximum permissions that an identity-based policy can grant to an entity", so the
/// boundary caps what those policies grant and grants nothing itself, and a role carrying none
/// is capped by nothing.
pub fn role_bars_action(
    iam_store: &IamState,
    role_arn: &str,
    service_principal: &str,
    action: &str,
    resource: &str,
) -> bool {
    if role_bars_assume(iam_store, role_arn, service_principal) {
        return true;
    }
    let Some(policies) = iam_store.principal_policies(role_arn) else {
        return false;
    };
    let documents = iam::prepare_documents(&policies.documents);
    let boundary = iam_store
        .permissions_boundary_document(role_arn)
        .map(|document| iam::prepare_documents(::std::slice::from_ref(&document)));
    let request = iam::Request::new(action, resource, &[]);
    let stated = iam::identity_decision_prepared(&documents, &request);
    // An attachment whose document this account does not hold is a grant this emulator cannot
    // read, so it cannot be the basis of a refusal — but it cannot overturn one either: an
    // explicit `Deny` in a document that IS held wins over every grant, including one whose
    // content is unknown here.
    let granted = stated == Decision::Allowed
        || (stated != Decision::Denied && !policies.uncarried.is_empty());
    // A call an identity-based policy explicitly DENIES is already barred on that deny, so no
    // ceiling is read for it.
    let capped = if stated == Decision::Denied {
        Decision::Allowed
    } else {
        boundary.as_ref().map_or(Decision::Allowed, |boundary| {
            iam::identity_decision_prepared(boundary, &request)
        })
    };
    !granted || capped != Decision::Allowed
}

/// Whether the role `role_arn` BARS `service_principal` from assuming it at all: the trust
/// document alone, which is the first gate [`role_bars_action`] runs and the whole of what a
/// WRITE that stores such a role is held to ([`unassumable_action_role`]).
///
/// Nothing is barred on evidence this emulator does not have (see the module docs): a value
/// this account's IAM holds no role under may belong to another account, and a document that
/// cannot be read as a policy at all shows nothing either, so each of those admits the
/// assume.
pub fn role_bars_assume(iam_store: &IamState, role_arn: &str, service_principal: &str) -> bool {
    let Some(role) = iam_store.roles.values().find(|role| role.arn == role_arn) else {
        return false;
    };
    role.assume_role_policy_document
        .as_deref()
        .and_then(|document| {
            ::service_common::iam_trust_policy::admits_service_principal(
                document,
                service_principal,
            )
        })
        == Some(false)
}

/// The ARN of the first role `payload` names that `service_principal` cannot assume, and
/// `None` for a payload whose every role it can.
///
/// A rule's action does not reach its target as whoever created it: each action that names
/// "the ARN of the IAM role that grants access to" its target is performed AS that role, so a
/// rule naming a role this service may not assume is a rule that could never deliver
/// anything. The write that would store such a rule is therefore refused with the role it
/// named ([`cannot_assume_role_message`]) rather than accepted and left dropping every
/// message, which is the only way a client learns of the misconfiguration at all.
///
/// Every role the payload names is read, in the order the payload names them — each action's
/// own, and the role the `errorAction` names, since the error action is an action of the rule
/// like any other — and the roles are the ones the model gives a `roleArn` member, including
/// the one an `http` action's `sigv4` authorization signs its delivery under.
pub fn unassumable_action_role(
    iam_store: &IamState,
    payload: &TopicRulePayload,
    service_principal: &str,
) -> Option<String> {
    payload
        .actions
        .iter()
        .chain(payload.error_action.as_ref())
        .flat_map(role_arns_of)
        .find(|role_arn| role_bars_assume(iam_store, role_arn, service_principal))
        .map(str::to_owned)
}

/// Every role ARN one action names, in the order the model declares the members carrying one.
///
/// A member the model gives no `roleArn` contributes none: a `lambda` action names a function
/// whose own resource policy admits the invocation, a `salesforce` action an endpoint and a
/// token, a `kafka` action a destination — and an `http` action's role is the one its `sigv4`
/// authorization signs the delivery under, which this service assumes exactly as it assumes
/// an action's own.
fn role_arns_of(action: &Action) -> Vec<&str> {
    let optional = [
        action.iot_analytics.as_ref().and_then(|it| it.role_arn.as_deref()),
        action
            .http
            .as_ref()
            .and_then(|it| it.auth.as_ref())
            .and_then(|auth| auth.sigv4.as_ref())
            .map(|sigv4| sigv4.role_arn.as_str()),
    ];
    [
        action.dynamo_db.as_ref().map(|it| it.role_arn.as_str()),
        action.dynamo_d_bv2.as_ref().map(|it| it.role_arn.as_str()),
        action.sns.as_ref().map(|it| it.role_arn.as_str()),
        action.sqs.as_ref().map(|it| it.role_arn.as_str()),
        action.kinesis.as_ref().map(|it| it.role_arn.as_str()),
        action.republish.as_ref().map(|it| it.role_arn.as_str()),
        action.s3.as_ref().map(|it| it.role_arn.as_str()),
        action.firehose.as_ref().map(|it| it.role_arn.as_str()),
        action.cloudwatch_metric.as_ref().map(|it| it.role_arn.as_str()),
        action.cloudwatch_alarm.as_ref().map(|it| it.role_arn.as_str()),
        action.cloudwatch_logs.as_ref().map(|it| it.role_arn.as_str()),
        action.elasticsearch.as_ref().map(|it| it.role_arn.as_str()),
        action.iot_events.as_ref().map(|it| it.role_arn.as_str()),
        action.iot_site_wise.as_ref().map(|it| it.role_arn.as_str()),
        action.step_functions.as_ref().map(|it| it.role_arn.as_str()),
        action.timestream.as_ref().map(|it| it.role_arn.as_str()),
        action.open_search.as_ref().map(|it| it.role_arn.as_str()),
        action.location.as_ref().map(|it| it.role_arn.as_str()),
        action.influx_db.as_ref().map(|it| it.role_arn.as_str()),
    ]
    .into_iter()
    .chain(optional)
    .flatten()
    .collect()
}

/// What AWS IoT answers a write naming a role it cannot assume with: the service and the
/// principal it acts as, the STS call it could not make, the role ARN the request submitted,
/// and the guidance that a role created or changed moments ago may not have propagated yet.
///
/// The variable part is the role ARN alone, echoed from the request between the fixed head and
/// the fixed tail.
#[must_use]
pub fn cannot_assume_role_message(service_principal: &str, role_arn: &str) -> String {
    format!(
        "AWS IoT ({service_principal}) is unable to assume role \
         ({}) on resource: {role_arn}.  If the role was just created or updated, please try \
         again in a few seconds.",
        ::service_common::iam_trust_policy::ASSUME_ROLE_ACTION
    )
}
