// SPDX-License-Identifier: CC0-1.0

//! How a resource whose handler call the stack's SERVICE ROLE is denied REPORTS that refusal,
//! end to end over the wire.
//!
//! RULE under test: **a handler call the stack's service role is not permitted is not made, and
//! what the resource's `ResourceStatusReason` carries is the answer the OWNING service would
//! have given — AWS's authorization sentence, naming the action the way THAT service names an
//! action in its own refusals, inside the diagnostic that service's SDK appends and the
//! envelope CloudFormation quotes a provider's answer in, classified `AccessDenied`.** So a
//! role holding every one of a resource type's handler permissions except the one its create
//! invokes fails that resource and creates nothing, while a role holding that one deploys it.
//!
//! Which spelling each half of the sentence carries is the refusing service's own wording and
//! no part of the decision — IAM compares an action name without regard to its case — so the
//! rows span the services whose wording differs: Amazon SNS names an action `SNS:<ApiName>`
//! (its own refusals, `service-…-sns…/src/state/authorization.rs`'s action prefix) and its SDK
//! client names the service `Sns`, where AWS Systems Manager's refusals name the action as its
//! model spells it and this emulator pins no SDK wording for it at all. The rows also span
//! which of IAM's rules withheld the call (no grant at all, an explicit `Deny`) and, as a
//! control no gate refusing every call could pass, a role the create IS granted to.
//!
//! Nothing here sleeps for a span the emulator owes: every wait polls for the CONDITION it is
//! about under a generous deadline.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

use crate::harness::{
    assert_sdk_diagnostic_with_attempts, create_stack, envelope_parts, failed_resource_reason,
    is_a_request_id, member, router, settled_stack_status, REGION,
};
use crate::service_role_permissions::service_role;
use crate::stack_lifecycle::{sns, ACCOUNT_ID};
use crate::update_rollback_recovery::{parameter, parameter_value};

/// The role session CloudFormation makes a stack's calls under, which an authorization refusal
/// names the caller by: `RoleARN` is the role "that CloudFormation assumes", and a refusal names
/// the SESSION of an assumed role rather than the role.
const SESSION: &str = "AWSCloudFormation";

/// The `HandlerErrorCode` class a call that was not permitted is reported under.
const ACCESS_DENIED_CLASS: &str = "AccessDenied";

/// The status a service answers a call the caller is not authorized to make with.
const UNAUTHORIZED_STATUS: u16 = 403;

/// The name Amazon SNS's own SDK client reports that service under, which is that model's
/// `sdkId` (`SNS`) written with only its initial capitalised.
const SNS_SDK_NAME: &str = "Sns";

/// One statement of an identity policy, as IAM's own grammar writes it.
fn statement(effect: &str, action: &str, resource: &str) -> Value {
    json!({"Effect": effect, "Action": action, "Resource": resource})
}

/// The service that OWNS the resource a row declares, which is the service the deployment's
/// call about it is made to — and so the service whose own wording the refusal carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Owner {
    Topic,
    Parameter,
}

impl Owner {
    /// The logical id the template declares that resource under.
    fn logical_id(self) -> &'static str {
        match self {
            Self::Topic => "Topic",
            Self::Parameter => "Param",
        }
    }

    /// The action the create of that resource invokes, SPELLED AS THE OWNING SERVICE SPELLS AN
    /// ACTION IN ITS OWN REFUSALS — which is what this suite is about.
    ///
    /// Amazon SNS words every action it withholds under the capitalised namespace
    /// (`SNS:CreateTopic`, as its own `AuthorizationError` sentences do), and AWS Systems
    /// Manager words one as its model spells it (`ssm:PutParameter`).
    fn reported_action(self) -> &'static str {
        match self {
            Self::Topic => "SNS:CreateTopic",
            Self::Parameter => "ssm:PutParameter",
        }
    }

    /// The action a POLICY of this row grants or denies, as a client writes one: the namespace
    /// in the lower case the IAM reference lists it in, whatever case the refusal then reports.
    fn granted_action(self) -> &'static str {
        match self {
            Self::Topic => "sns:CreateTopic",
            Self::Parameter => "ssm:PutParameter",
        }
    }

    /// The name Amazon SNS's SDK client reports its service under, or `None` for a service whose
    /// SDK wording this emulator pins nothing for — whose refusal is reported as that service
    /// worded it and with no diagnostic invented for it.
    fn sdk_name(self) -> Option<&'static str> {
        match self {
            Self::Topic => Some(SNS_SDK_NAME),
            Self::Parameter => None,
        }
    }
}

/// The name a row's resource is created under, and the ARN a statement — and the refusal —
/// names it by.
struct Named {
    stack: String,
    resource: String,
    target: String,
}

impl Named {
    fn of(owner: Owner, stack: &str) -> Self {
        let resource = match owner {
            Owner::Topic => format!("{stack}-resource"),
            // A Parameter Store parameter is named as a path.
            Owner::Parameter => format!("/{stack}/resource"),
        };
        let target = match owner {
            Owner::Topic => format!("arn:aws:sns:{REGION}:{ACCOUNT_ID}:{resource}"),
            Owner::Parameter => {
                format!("arn:aws:ssm:{REGION}:{ACCOUNT_ID}:parameter{resource}")
            }
        };
        Self {
            stack: stack.to_string(),
            resource,
            target,
        }
    }
}

/// The `Resources` section a row deploys: the one resource its owner names.
fn declared(owner: Owner, named: &Named) -> Value {
    match owner {
        Owner::Topic => json!({
            "Topic": {
                "Type": "AWS::SNS::Topic",
                "Properties": {"TopicName": named.resource},
            },
        }),
        Owner::Parameter => json!({"Param": parameter(&named.resource, "made-by-role")}),
    }
}

/// Which of IAM's rules withheld the call, or `None` for a row the role is permitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Withheld {
    NoGrant,
    ExplicitDeny,
}

/// One row: the stack it deploys, which service owns its resource, what the role's one inline
/// policy says, and what withheld the call.
struct Row {
    case: &'static str,
    stack: &'static str,
    owner: Owner,
    /// The statements of the role's inline policy, over the action the create invokes.
    statements: fn(Owner) -> Value,
    withheld: Option<Withheld>,
}

fn rows() -> Vec<Row> {
    vec![
        // The least-privilege shape the rule exists for: a role holding every one of the type's
        // other handler permissions and not the one its create invokes.
        Row {
            case: "a topic whose create is the one handler permission the role lacks",
            stack: "denied-topic-create",
            owner: Owner::Topic,
            statements: |_| {
                json!([
                    statement("Allow", "sns:DeleteTopic", "*"),
                    statement("Allow", "sns:GetTopicAttributes", "*"),
                    statement("Allow", "sns:SetTopicAttributes", "*"),
                    statement("Allow", "sns:TagResource", "*"),
                    statement("Allow", "sns:ListTagsForResource", "*"),
                ])
            },
            withheld: Some(Withheld::NoGrant),
        },
        // "An explicit deny in any policy overrides any allows", however wide the rest is.
        Row {
            case: "a topic whose create an explicit deny refuses",
            stack: "deny-statement-topic-create",
            owner: Owner::Topic,
            statements: |owner| {
                json!([
                    statement("Allow", "*", "*"),
                    statement("Deny", owner.granted_action(), "*"),
                ])
            },
            withheld: Some(Withheld::ExplicitDeny),
        },
        // Another service's refusal, reported in ITS wording: the action as its model spells it,
        // and no SDK diagnostic, this emulator pinning none for that service.
        Row {
            case: "a parameter whose write the role is allowed nothing of",
            stack: "denied-parameter-write",
            owner: Owner::Parameter,
            statements: |_| json!([statement("Allow", "sns:*", "*")]),
            withheld: Some(Withheld::NoGrant),
        },
        // The CONTROL: the same deployment under a role that IS granted the call.
        Row {
            case: "a topic whose create the role is granted",
            stack: "granted-topic-create",
            owner: Owner::Topic,
            statements: |owner| json!([statement("Allow", owner.granted_action(), "*")]),
            withheld: None,
        },
    ]
}

/// Whether the owning service holds the resource right now, read through that service's OWN
/// wire — which is what says whether the call was made at all.
async fn owning_service_holds(
    router: &MultiServiceRouter,
    case: &str,
    owner: Owner,
    named: &Named,
) -> bool {
    match owner {
        Owner::Topic => {
            let (http_status, body) =
                sns(router, "GetTopicAttributes", &[("TopicArn", &named.target)]).await;
            assert!(
                matches!(http_status, 200 | 400 | 404),
                "case {case:?}: GetTopicAttributes answered {http_status} {body}"
            );
            http_status == 200
        }
        Owner::Parameter => parameter_value(router, &named.resource).await.is_some(),
    }
}

/// RULE: the refusal a denied handler call is reported with is the owning service's own — its
/// sentence, its spelling of the action, its SDK's diagnostic — and nothing was created.
#[tokio::test]
async fn a_denied_handler_call_is_reported_in_the_owning_services_own_wording() {
    for row in rows() {
        let case = row.case;
        let router = router();
        let named = Named::of(row.owner, row.stack);
        let role_name = format!("{}-deployer", row.stack);
        let role_arn = service_role(&router, &role_name, (row.statements)(row.owner)).await;
        let body = json!({"Resources": declared(row.owner, &named)}).to_string();
        let (http_status, created) = create_stack(
            &router,
            &named.stack,
            &body,
            &[member("RoleARN", &role_arn)],
        )
        .await;
        assert_eq!(
            http_status, 200,
            "case {case:?}: CreateStack must be accepted — the decision is the RESOURCE's, not \
             the request's — got {http_status} {created}"
        );

        // Every wait below is the target's own shared waiter: what is waited FOR is the
        // CONDITION (the stack settling, the resource's event being recorded), never a span of
        // the clock.
        let settled = settled_stack_status(case, &router, REGION, &named.stack).await;

        let Some(withheld) = row.withheld else {
            // The control: the call the role IS granted was made, so the stack completes and the
            // owning service holds the resource.
            assert_eq!(
                settled,
                status::CREATE_COMPLETE,
                "case {case:?}: expected the granted deployment to complete"
            );
            let held = owning_service_holds(&router, case, row.owner, &named).await;
            assert!(
                held,
                "case {case:?}: expected the owning service to hold {:?}",
                named.resource
            );
            continue;
        };

        // A resource that failed its create rolls back like any other, leaving nothing behind.
        assert_eq!(
            settled,
            status::ROLLBACK_COMPLETE,
            "case {case:?}: expected the refused deployment to roll back"
        );
        let held = owning_service_holds(&router, case, row.owner, &named).await;
        assert!(
            !held,
            "case {case:?}: a call that was not made must have created nothing, yet the owning \
             service holds {:?}",
            named.resource
        );

        let recorded = failed_resource_reason(
            case,
            &router,
            REGION,
            &named.stack,
            row.owner.logical_id(),
            resource_status::CREATE_FAILED,
        )
        .await;

        // The envelope: the provider's own message, quoted, with the resource request's token
        // and the class a call that was not permitted is filed under.
        let (quoted, token, class) = envelope_parts(case, &recorded);
        assert_eq!(
            class, ACCESS_DENIED_CLASS,
            "case {case:?}: expected the failure classified as a call that was not permitted, \
             got {class:?} out of {recorded:?}"
        );
        assert!(
            is_a_request_id(&token),
            "case {case:?}: expected the token of the resource request, got {token:?}"
        );

        // ...and inside it, AWS's authorization sentence as the OWNING service words it: the
        // role session the call was made as, that service's spelling of the action, the ARN the
        // call was about, and which of IAM's rules withheld it.
        let action = row.owner.reported_action();
        let clause = match withheld {
            Withheld::ExplicitDeny => {
                ::service_common::iam_authorization::IDENTITY_POLICY_EXPLICIT_DENY.to_string()
            }
            Withheld::NoGrant => {
                ::service_common::iam_authorization::no_identity_policy_allows(action)
            }
        };
        let sentence = ::service_common::iam_authorization::not_authorized_by_identity_policy(
            &format!("arn:aws:sts::{ACCOUNT_ID}:assumed-role/{role_name}/{SESSION}"),
            action,
            &named.target,
            &clause,
        );
        assert!(
            quoted.contains(&sentence),
            "case {case:?}: expected the refusal {sentence:?} in the quoted message, got \
             {quoted:?}"
        );

        // ...followed, for a service whose SDK's diagnostic this emulator words, by the call's
        // own: the service as its SDK names it, the 403 it answered, the id of the call and the
        // attempts the SDK made — each of the FORM that SDK words rather than one recorded value.
        // A provider that frames an answer in wording of its own carries the sentence inside
        // that frame, which is why what every row is held to is that the sentence is there.
        match row.owner.sdk_name() {
            Some(sdk_name) => {
                assert!(
                    quoted.starts_with(&sentence),
                    "case {case:?}: expected the quoted message to open with the refusal \
                     {sentence:?}, got {quoted:?}"
                );
                assert_sdk_diagnostic_with_attempts(case, &quoted, sdk_name, UNAUTHORIZED_STATUS);
            }
            None => assert!(
                !quoted.contains(" (Service: "),
                "case {case:?}: a refusal of a service this emulator pins no SDK wording for \
                 must be reported as that service worded it, with no diagnostic invented for \
                 it, got {quoted:?}"
            ),
        }
    }
}
