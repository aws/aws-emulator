// SPDX-License-Identifier: CC0-1.0

//! SEVERAL deployment lifecycle hooks configured at ONE lifecycle stage, driven end to end
//! over the shared wire harness in [`crate::ecs_wire`].
//!
//! The rule under test:
//!
//! > Every hook a `deploymentConfiguration` configures is a hook of its own. Reaching a
//! > lifecycle stage reaches EVERY hook configured at it, so a stage carrying several `PAUSE`
//! > hooks holds the rollout at all of them at once — one `AWAITING_ACTION`
//! > `lifecycleHookDetails` entry with a `hookId` of its own per configured hook — and each of
//! > them takes its own `ContinueServiceDeployment`: the rollout leaves the stage only once
//! > every hook of it has been acted on. While the rollout is still standing at that stage, a
//! > `hookId` of it presented again with the action its hook was already closed by asks for a
//! > state the rollout is already in, so the call is answered as the one it repeats and writes
//! > nothing, while the OTHER action names an action the rollout can no longer take there and
//! > is refused. Only a stage ONE hook names twice is one pause, since that is one hook.
//!
//! The docs the rule is read off:
//!
//! * `DeploymentConfiguration$lifecycleHooks`: "An array of deployment lifecycle hook objects
//!   to run custom logic or pause the deployment at specific stages of the deployment
//!   lifecycle."
//! * `DeploymentLifecycleHook$targetType`: "PAUSE - Pauses the deployment at the specified
//!   lifecycle stage until you call ContinueServiceDeployment to continue or roll back."
//! * `DeploymentLifecycleHook$lifecycleStages`: "The lifecycle stages at which to run the
//!   hook."
//! * `DeploymentLifecycleHookDetail$hookId`: "The ID of the lifecycle hook. Use this value
//!   when calling ContinueServiceDeployment to continue or roll back a paused deployment."
//! * `ContinueServiceDeployment$hookId`: "The ID of the paused lifecycle hook to act on."
//! * `ContinueServiceDeployment$action`: "CONTINUE - Proceeds the deployment to the next
//!   lifecycle stage. ROLLBACK - Rolls back the deployment to the previous service revision."
//! * `InvalidParameterException`: "The specified parameter isn't valid."
//!
//! The rows differ along HOW MANY hooks one stage carries (one, two, three), whether a further
//! stage lies behind it, and whether the stage is named once or twice by one hook — and every
//! row with more than one hook at its stage repeats the action on each hook it has already
//! acted on, so the repeat is read at every count. Every
//! wait is on a CONDITION, looked for again until it holds; nothing asserts on how long
//! anything took.
//!
//! The sibling suite [`crate::service_deployment_lifecycle_hooks`] pins what ONE hook per stage
//! does; [`crate::pause_hook_rollback_events`] pins what the ROLLBACK action taken at such a
//! hook announces.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    cluster_with_capacity, list, ok, refusal, register_definition, service, string,
};

/// The cluster every service below is created in.
const CLUSTER: &str = "pausestage";

/// The `DeploymentLifecycleHookStatus` of a `PAUSE` hook the rollout is waiting at.
const AWAITING_ACTION: &str = "AWAITING_ACTION";

/// The `ServiceDeploymentStatus` of a rollout that is still under way.
const IN_PROGRESS: &str = "IN_PROGRESS";

/// The `ServiceDeploymentStatus` of a rollout that reached the steady state it was rolling
/// out.
const SUCCESSFUL: &str = "SUCCESSFUL";

/// The modelled error a `hookId` naming no hook this call can act on earns.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The whole sentence such a `hookId` is refused with — fixed text, which covers a hook id
/// already acted on ("completed").
const HOOK_UNAVAILABLE_MESSAGE: &str = "Provided hookId is either completed, unavailable, or \
                                        not associated with the given Resource ARN";

/// How often a poll looks again, and how long it keeps looking: generous, since every wait is
/// on a CONDITION and stops the instant it holds.
const LOOK_INTERVAL: Duration = Duration::from_millis(50);
const LOOK_BUDGET: Duration = Duration::from_secs(60);

/// One row: how many `PAUSE` hooks one stage carries, and what lies behind them.
struct Row {
    case: &'static str,
    /// The stage those hooks are configured at, chosen from the stages a `PAUSE` hook may name
    /// and that `ServiceDeploymentLifecycleStage` reports under their own name.
    stage: &'static str,
    /// How many hook entries the configuration puts at that stage.
    hooks: usize,
    /// Whether each of those entries names the stage TWICE, which is still one pause per
    /// entry.
    repeated: bool,
    /// A further stage the configuration puts one hook at, reached once the stage above has
    /// been left.
    behind: Option<&'static str>,
}

/// The rows this suite spans.
const ROWS: [Row; 5] = [
    Row {
        case: "one hook at the stage",
        stage: "POST_SCALE_UP",
        hooks: 1,
        repeated: false,
        behind: None,
    },
    Row {
        case: "two hooks sharing one stage",
        stage: "PRE_SCALE_UP",
        hooks: 2,
        repeated: false,
        behind: None,
    },
    Row {
        case: "three hooks sharing one stage",
        stage: "POST_TEST_TRAFFIC_SHIFT",
        hooks: 3,
        repeated: false,
        behind: None,
    },
    Row {
        case: "two hooks sharing a stage with a further stage behind them",
        stage: "RECONCILE_SERVICE",
        hooks: 2,
        repeated: false,
        behind: Some("POST_PRODUCTION_TRAFFIC_SHIFT"),
    },
    Row {
        case: "two hooks each naming one stage twice",
        stage: "POST_SCALE_UP",
        hooks: 2,
        repeated: true,
        behind: None,
    },
];

/// A `PAUSE` lifecycle hook configured for `stages`.
pub(crate) fn pause_hook(stages: &[&str]) -> Value {
    json!({
        "targetType": "PAUSE",
        "lifecycleStages": stages,
    })
}

/// A blue/green deployment configuration carrying `hooks`.
pub(crate) fn configuration(hooks: Vec<Value>) -> Value {
    json!({
        "strategy": "BLUE_GREEN",
        // "You must provide this parameter when you use the BLUE_GREEN deployment strategy."
        "bakeTimeInMinutes": 1,
        "lifecycleHooks": hooks,
    })
}

/// Create a service of one task under `deployment_configuration`, and answer the ARN of the
/// service deployment its release is recorded as.
async fn create_service(
    router: &MultiServiceRouter,
    cluster: &str,
    name: &str,
    definition: &str,
    deployment_configuration: Option<Value>,
    case: &str,
) -> String {
    let mut request = json!({
        "cluster": cluster,
        "serviceName": name,
        "taskDefinition": definition,
        "desiredCount": 1,
        "launchType": "EC2",
    });
    if let Some(held) = deployment_configuration {
        request["deploymentConfiguration"] = held;
    }
    let body = ok(router, "CreateService", request, case).await;
    string(&body["service"], "currentServiceDeployment", case)
}

/// The stored rollout `arn` names, as `DescribeServiceDeployments` reports it.
pub(crate) async fn describe_deployment(
    router: &MultiServiceRouter,
    arn: &str,
    case: &str,
) -> Value {
    let body = ok(
        router,
        "DescribeServiceDeployments",
        json!({ "serviceDeploymentArns": [arn] }),
        case,
    )
    .await;
    list(&body, "serviceDeployments", case)
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected the rollout {arn} back, got {body}"))
        .clone()
}

/// The `hookId`s of every hook of `deployment` that is waiting for an action, in the order
/// they are reported.
pub(crate) fn waiting_hook_ids(deployment: &Value, case: &str) -> Vec<String> {
    list(deployment, "lifecycleHookDetails", case)
        .into_iter()
        .filter(|hook| hook["status"] == json!(AWAITING_ACTION))
        .map(|hook| string(&hook, "hookId", case))
        .collect()
}

/// Re-read the rollout `arn` until `held` holds of it, and answer it.
pub(crate) async fn poll_deployment(
    router: &MultiServiceRouter,
    arn: &str,
    what: &str,
    case: &str,
    held: impl Fn(&Value) -> bool,
) -> Value {
    let deadline = Instant::now() + LOOK_BUDGET;
    loop {
        let deployment = describe_deployment(router, arn, case).await;
        if held(&deployment) {
            return deployment;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {what}, got {deployment}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// Take `action` on the hook `hook_id` of the rollout `arn`.
pub(crate) async fn continue_deployment(
    router: &MultiServiceRouter,
    arn: &str,
    hook_id: &str,
    action: &str,
    case: &str,
) -> String {
    let body = ok(
        router,
        "ContinueServiceDeployment",
        json!({ "serviceDeploymentArn": arn, "hookId": hook_id, "action": action }),
        case,
    )
    .await;
    string(&body, "serviceDeploymentArn", case)
}

/// RULE: every `PAUSE` hook configured at the stage a rollout reaches is waiting there at
/// once, with a `hookId` of its own, and each of them takes its own `CONTINUE` — the rollout
/// leaves the stage only once every one of them has been acted on, and an id of that stage
/// presented again with the action it was closed by is the call it repeats.
#[tokio::test]
async fn every_pause_hook_of_one_stage_waits_with_an_id_of_its_own() {
    let router = service();
    cluster_with_capacity(&router, CLUSTER, "capacity").await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let family = format!("pausestage-{index}");
        let definition = register_definition(&router, &family, case).await;
        let name = format!("pausestage-service-{index}");
        let stages: Vec<&str> = if row.repeated {
            vec![row.stage, row.stage]
        } else {
            vec![row.stage]
        };
        let mut hooks: Vec<Value> = (0..row.hooks).map(|_| pause_hook(&stages)).collect();
        if let Some(behind) = row.behind {
            hooks.push(pause_hook(&[behind]));
        }
        let arn = create_service(
            &router,
            CLUSTER,
            &name,
            &definition,
            Some(configuration(hooks)),
            case,
        )
        .await;

        // Reaching the stage reaches every hook of it: the rollout stands there with one
        // waiting hook per configured hook, however often each of them names the stage.
        let deployment = poll_deployment(
            &router,
            &arn,
            &format!("{} hook(s) waiting at {}", row.hooks, row.stage),
            case,
            |deployment| waiting_hook_ids(deployment, case).len() >= row.hooks,
        )
        .await;
        let mut waiting = waiting_hook_ids(&deployment, case);
        assert_eq!(
            waiting.len(),
            row.hooks,
            "case {case:?}: expected exactly {} hook(s) waiting at {}, got {deployment}",
            row.hooks,
            row.stage
        );
        let distinct = {
            let mut held = waiting.clone();
            held.sort();
            held.dedup();
            held.len()
        };
        assert_eq!(
            distinct,
            waiting.len(),
            "case {case:?}: expected a hookId of its own per waiting hook, got {waiting:?}"
        );
        assert_eq!(
            deployment["lifecycleStage"],
            json!(row.stage),
            "case {case:?}: expected the rollout to stand at {}, got {deployment}",
            row.stage
        );

        // Each waiting hook takes its OWN continue, and the rollout stays at the stage while
        // any of them is still waiting.
        let last = waiting.pop().unwrap_or_else(|| {
            panic!("case {case:?}: expected at least one waiting hook, got {deployment}")
        });
        for spent in &waiting {
            let answered = continue_deployment(&router, &arn, spent, "CONTINUE", case).await;
            assert_eq!(
                answered, arn,
                "case {case:?}: expected the continued rollout's own ARN"
            );
            let standing = describe_deployment(&router, &arn, case).await;
            assert_eq!(
                standing["status"],
                json!(IN_PROGRESS),
                "case {case:?}: expected the rollout to stay under way while a hook of its \
                 stage waits, got {standing}"
            );
            assert_eq!(
                standing["lifecycleStage"],
                json!(row.stage),
                "case {case:?}: expected the rollout to stay at {} while a hook of it waits, \
                 got {standing}",
                row.stage
            );
            assert!(
                waiting_hook_ids(&standing, case).contains(&last),
                "case {case:?}: expected the hooks not acted on to keep waiting, got {standing}"
            );
            // The rollout is STILL standing at that hook's stage, so the id is one of the ids
            // it reports for where it stands: the same action presented on it again asks for a
            // state the rollout is already in and is answered as the call it repeats, echoing
            // the rollout's ARN. The OTHER action is one the rollout can no longer take at that
            // hook, so it earns the sentence that states the id names none of the hooks this
            // call can act on. Neither writes anything.
            let answered = continue_deployment(&router, &arn, spent, "CONTINUE", case).await;
            assert_eq!(
                answered, arn,
                "case {case:?}: expected the repeated CONTINUE to answer the rollout's own ARN, \
                 got {answered:?}"
            );
            let (code, message) = refusal(
                &router,
                "ContinueServiceDeployment",
                json!({
                    "serviceDeploymentArn": &arn,
                    "hookId": spent,
                    "action": "ROLLBACK",
                }),
                case,
            )
            .await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (INVALID_PARAMETER, HOOK_UNAVAILABLE_MESSAGE),
                "case {case:?}: expected ROLLBACK on a continued hook to be refused, got {code} \
                 with {message:?}"
            );
            let repeated = describe_deployment(&router, &arn, case).await;
            assert_eq!(
                (
                    waiting_hook_ids(&repeated, case),
                    repeated["status"].clone(),
                    repeated["lifecycleStage"].clone()
                ),
                (
                    waiting_hook_ids(&standing, case),
                    json!(IN_PROGRESS),
                    json!(row.stage)
                ),
                "case {case:?}: expected a repeated action to move nothing, got {repeated}"
            );
        }

        // The last of them takes the rollout off the stage: to the stage behind it when its
        // configuration put one there, and to the end of the rollout when it did not.
        continue_deployment(&router, &arn, &last, "CONTINUE", case).await;
        match row.behind {
            Some(behind) => {
                let next = poll_deployment(
                    &router,
                    &arn,
                    &format!("the rollout to reach {behind}"),
                    case,
                    |deployment| deployment["lifecycleStage"] == json!(behind),
                )
                .await;
                assert_eq!(
                    waiting_hook_ids(&next, case).len(),
                    1,
                    "case {case:?}: expected the one hook configured at {behind} to be \
                     waiting, got {next}"
                );
            }
            None => {
                poll_deployment(
                    &router,
                    &arn,
                    &format!("the rollout to reach {SUCCESSFUL}"),
                    case,
                    |deployment| deployment["status"] == json!(SUCCESSFUL),
                )
                .await;
            }
        }
    }
}
