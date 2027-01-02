// SPDX-License-Identifier: CC0-1.0

//! The SENTENCE a refused parameter earns, and WHEN that refusal is decided — driven end to
//! end over the shared wire harness in [`crate::ecs_wire`].
//!
//! # The rules under test
//!
//! > An error message is part of the contract, and which words a refusal is written in belongs
//! > to the OPERATION that answers it: a batch read past the hundred entries one call may ask
//! > about states its own bound in its own sentence, naming the list the way that operation's
//! > refusal names it (the member's ids for the reads that take ids, the resource for the one
//! > that counts elements), and a listing past its page-size range names the page-size member
//! > the way its own refusal spells it. None of them is worded from a shape of the request.
//!
//! > A bound on what the REQUEST ITSELF carries is a property of the request alone, so it is
//! > weighed before any reference the request names is resolved against the account's state:
//! > a placement whose overrides are longer than the 8192 characters that member publishes is
//! > told so whatever its network configuration names, rather than told something about a
//! > subnet — and the overrides are measured as the member documents them, over the JSON they
//! > travel as, so the structure AT the bound is served.
//!
//! > A `task` identifier has a FORM, and the form is a property of the request alone, so it is
//! > judged before the identifier is resolved: a member that carries no identifier at all is
//! > refused as blank, a value that is neither of the two forms the member documents ("the
//! > task ID or full ARN of the task") is refused as an invalid identifier, and a value divided
//! > into more segments than a task identifier's path holds is refused as the malformed
//! > identifier it is. Only a value whose form IS a task identifier's goes on to be resolved,
//! > and is then refused for what resolution found. Every operation that takes such a member
//! > answers the same way.
//!
//! # What the rows span
//!
//! The batch rows span the three reads that take a hundred-entry list, each at the bound and
//! one entry past it. The page-size rows span the three families of page-size wording this API
//! carries, at both ends of each range and at a bound that is accepted. The overrides rows span
//! the bound itself and values past it, against a network configuration that resolves and one
//! that does not. The identifier rows span each way a value can carry no identifier
//! (whitespace of three kinds), each way it can be neither documented form (another of this
//! service's resources, the right length in the wrong characters, each id length), and the
//! separator count — against the control that reaches resolution, for both operations that take
//! a single required `task`.

use serde_json::{json, Value};

use crate::ecs_wire::{
    answered, cluster_with_capacity, create_cluster, list, ok, refusal, register_capacity, service,
    string, ACCOUNT, AWSVPC_SUBNET, SIGNED_REGION,
};
use crate::task_lifecycle::container;

/// The modelled error every refusal below takes.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// How many entries a batch read may ask about, and how many a page may hold.
const MAX_BATCH: usize = 100;

/// The one container every override of this suite is addressed to.
const CONTAINER: &str = "app";

/// One batch-read row: the read, the member that carries its hundred-entry list, an entry of
/// the shape that member takes, and the sentence that operation bounds the list with.
struct BatchRow {
    case: &'static str,
    operation: &'static str,
    member: &'static str,
    entry: fn(usize) -> String,
    sentence: &'static str,
}

#[tokio::test]
async fn each_batch_read_states_its_own_bound_in_its_own_sentence() {
    let router = service();
    let cluster = "sentencebatch";
    create_cluster(&router, cluster, "fixture").await;

    // One row per read that takes a hundred-entry list.
    let rows: [BatchRow; 3] = [
        BatchRow {
            case: "the clusters of a describe",
            operation: "DescribeClusters",
            member: "clusters",
            entry: |index| format!("sentencecluster{index}"),
            sentence: "Clusters cannot have more than 100 elements",
        },
        BatchRow {
            case: "the container instances of a describe",
            operation: "DescribeContainerInstances",
            member: "containerInstances",
            entry: |index| format!("{index:08x}-0000-0000-0000-000000000000"),
            sentence: "instanceIds can have at most 100 items.",
        },
        BatchRow {
            case: "the tasks of a describe",
            operation: "DescribeTasks",
            member: "tasks",
            entry: |index| format!("f{index:031x}"),
            sentence: "taskIds can have at most 100 items.",
        },
    ];

    for BatchRow {
        case,
        operation,
        member,
        entry,
        sentence,
    } in rows
    {
        // The two reads that are scoped by a cluster take one; `DescribeClusters` names the
        // clusters themselves and takes no `cluster` member at all.
        let scope = |request: &mut Value| {
            if operation != "DescribeClusters" {
                request["cluster"] = json!(cluster);
            }
        };
        // AT the bound the read is served: the bound refuses the count past it, not the list.
        let within: Vec<String> = (0..MAX_BATCH).map(entry).collect();
        let mut request = json!({});
        scope(&mut request);
        request[member] = json!(within);
        let body = ok(&router, operation, request, case).await;
        assert_eq!(
            list(&body, "failures", case).len(),
            MAX_BATCH,
            "case {case:?}: expected a failure per entry the account holds nothing for, got \
             {body}"
        );

        // And one entry past it earns this operation's own sentence.
        let past: Vec<String> = (0..=MAX_BATCH).map(entry).collect();
        let mut request = json!({});
        scope(&mut request);
        request[member] = json!(past);
        let (code, message) = refusal(&router, operation, request, case).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, sentence),
            "case {case:?}: expected the sentence this read states its bound in, got {code:?} \
             with {message:?}"
        );
    }
}

#[tokio::test]
async fn each_listing_names_the_page_size_member_as_its_own_refusal_spells_it() {
    let router = service();

    // One row per listing: the page size it asks for and the sentence that listing answers.
    // The three families this API carries are all here — the listings that name the BOUND the
    // value crossed, the one that capitalises both words of the member, and the ones that state
    // the whole range at either end.
    let rows: [(&str, &str, Value, &str); 6] = [
        (
            "an account-setting page above its own range",
            "ListAccountSettings",
            json!({ "maxResults": 11 }),
            "Max Results can not be greater than 10",
        ),
        (
            "an account-setting page below its own range",
            "ListAccountSettings",
            json!({ "maxResults": -1 }),
            "Max Results can not be lesser than 1",
        ),
        (
            "a cluster page above its range",
            "ListClusters",
            json!({ "maxResults": 101 }),
            "Max results can not be greater than 100",
        ),
        (
            "a cluster page below its range",
            "ListClusters",
            json!({ "maxResults": 0 }),
            "Max results can not be lesser than 1",
        ),
        (
            "a daemon page above its range",
            "ListDaemonTaskDefinitions",
            json!({ "maxResults": 101 }),
            "MaxResults must be a positive number between 1-100.",
        ),
        (
            "a daemon page below its range",
            "ListDaemonTaskDefinitions",
            json!({ "maxResults": 0 }),
            "MaxResults must be a positive number between 1-100.",
        ),
    ];

    for (case, operation, request, sentence) in rows {
        let (code, message) = refusal(&router, operation, request, case).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, sentence),
            "case {case:?}: expected the sentence this listing words its page size in, got \
             {code:?} with {message:?}"
        );
    }

    // Each published bound is INSIDE the range, so each is served: it is the count past the
    // bound that is refused, not the member.
    for (case, operation, request) in [
        (
            "the largest page of account settings",
            "ListAccountSettings",
            json!({ "maxResults": 10 }),
        ),
        (
            "the smallest page of account settings",
            "ListAccountSettings",
            json!({ "maxResults": 1 }),
        ),
        (
            "the largest page of clusters",
            "ListClusters",
            json!({ "maxResults": 100 }),
        ),
    ] {
        ok(&router, operation, request, case).await;
    }
}

/// How many characters the overrides a placement hands one container may take, over the JSON
/// they travel as — `RunTask$overrides`: "A total of 8192 characters are allowed for overrides.
/// This limit includes the JSON formatting characters of the override structure."
const MAX_OVERRIDES: usize = 8_192;

/// The environment variable the overrides of this suite carry.
const PAYLOAD_KEY: &str = "PAYLOAD";

/// The characters the JSON of such an override takes BESIDE the value: the document
/// `{"environment":[{"name":"<key>","value":"<value>"}]}` with an empty value.
fn overrides_framing() -> usize {
    let document = json!({ "environment": [{ "name": PAYLOAD_KEY, "value": "" }] });
    document.to_string().chars().count()
}

/// Overrides for [`CONTAINER`] whose JSON is `length` characters long.
fn overrides_of_length(length: usize) -> Value {
    let value = "v".repeat(length - overrides_framing());
    json!({
        "containerOverrides": [{
            "name": CONTAINER,
            "environment": [{ "name": PAYLOAD_KEY, "value": value }],
        }]
    })
}

#[tokio::test]
async fn a_placements_overrides_are_bounded_before_the_network_it_names_is_resolved() {
    let router = service();
    let cluster = "sentenceoverrides";
    cluster_with_capacity(&router, cluster, "fixture").await;
    let bridge = ok(
        &router,
        "RegisterTaskDefinition",
        json!({
            "family": "sentenceoverridesbridge",
            "networkMode": "bridge",
            "requiresCompatibilities": ["EC2"],
            "containerDefinitions": [container(CONTAINER, "public.ecr.aws/nginx/nginx:latest")],
        }),
        "fixture",
    )
    .await;
    let bridge = string(&bridge["taskDefinition"], "taskDefinitionArn", "fixture");
    let awsvpc = ok(
        &router,
        "RegisterTaskDefinition",
        json!({
            "family": "sentenceoverridesawsvpc",
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["EC2"],
            "containerDefinitions": [container(CONTAINER, "public.ecr.aws/nginx/nginx:latest")],
        }),
        "fixture",
    )
    .await;
    let awsvpc = string(&awsvpc["taskDefinition"], "taskDefinitionArn", "fixture");

    /// A subnet the account holds no record of, so a placement into it resolves nothing.
    const ABSENT_SUBNET: &str = "subnet-0fffffffffffffff0";

    let configuration = |subnet: &str| {
        json!({
            "awsvpcConfiguration": {
                "subnets": [subnet],
                "securityGroups": ["sg-0123456789abcdef0"],
            }
        })
    };
    let sentence = "Container Overrides length must be at most 8192";

    // One character past the bound is refused with the published bound's sentence — whatever
    // the network configuration names, which is the ORDER the rule states: the request's own
    // size is weighed before the subnets it names are resolved.
    for (case, subnet, length) in [
        ("one character past the bound, subnet absent", ABSENT_SUBNET, MAX_OVERRIDES + 1),
        ("far past the bound, subnet absent", ABSENT_SUBNET, MAX_OVERRIDES * 2),
        ("one character past the bound, subnet held", AWSVPC_SUBNET, MAX_OVERRIDES + 1),
    ] {
        let (code, message) = refusal(
            &router,
            "RunTask",
            json!({
                "cluster": cluster,
                "taskDefinition": awsvpc.clone(),
                "launchType": "EC2",
                "count": 1,
                "networkConfiguration": configuration(subnet),
                "overrides": overrides_of_length(length),
            }),
            case,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, sentence),
            "case {case:?}: expected the overrides bound to be answered first, got {code:?} \
             with {message:?}"
        );
    }

    // AT the bound the overrides are inside it, so the placement goes on to resolve what it
    // names — and is refused for THAT, which is the control that makes every row above
    // attributable to the size and nothing else.
    let case = "at the bound, subnet absent";
    let (code, message) = refusal(
        &router,
        "RunTask",
        json!({
            "cluster": cluster,
            "taskDefinition": awsvpc.clone(),
            "launchType": "EC2",
            "count": 1,
            "networkConfiguration": configuration(ABSENT_SUBNET),
            "overrides": overrides_of_length(MAX_OVERRIDES),
        }),
        case,
    )
    .await;
    assert_eq!(code.as_str(), INVALID_PARAMETER, "case {case:?}: got {message:?}");
    assert!(
        message.contains(ABSENT_SUBNET),
        "case {case:?}: expected the subnet the placement could not resolve, got {message:?}"
    );

    // And overrides at the bound are SERVED where there is nothing else to refuse: the task is
    // placed with them.
    let case = "at the bound, nothing else to refuse";
    let (status, body) = answered(
        &router,
        "RunTask",
        json!({
            "cluster": cluster,
            "taskDefinition": bridge.clone(),
            "launchType": "EC2",
            "count": 1,
            "overrides": overrides_of_length(MAX_OVERRIDES),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected overrides of exactly the published length to be served, got \
         {status} with {body}"
    );
    assert_eq!(
        list(&body, "tasks", case).len(),
        1,
        "case {case:?}: expected the task to be placed, got {body}"
    );

    // The other placement publishes the same bound on the same member, so it answers the same
    // sentence.
    let instance = register_capacity(&router, cluster, "fixture").await;
    let case = "the other placement, past the bound";
    let (code, message) = refusal(
        &router,
        "StartTask",
        json!({
            "cluster": cluster,
            "taskDefinition": bridge,
            "containerInstances": [instance],
            "overrides": overrides_of_length(MAX_OVERRIDES + 1),
        }),
        case,
    )
    .await;
    assert_eq!(
        (code.as_str(), message.as_str()),
        (INVALID_PARAMETER, sentence),
        "case {case:?}: expected the same bound's sentence, got {code:?} with {message:?}"
    );
}

/// One identifier row: the value a `task` member carries and the sentence its FORM earns.
///
/// `sentence` is the one both operations state; `length_sentence` is the rows where they differ,
/// because the sentence about the id's LENGTH names the identifier as the refusing operation
/// names it — `StopTask` the id itself, `ExecuteCommand` the member the request carried it in
/// (RECORDED wording of each).
struct FormRow {
    case: &'static str,
    task: String,
    sentence: &'static str,
    execute_command_sentence: &'static str,
}

impl FormRow {
    /// A row both operations state the SAME sentence for, which is every form but the one about
    /// the id's length.
    fn shared(case: &'static str, task: String, sentence: &'static str) -> Self {
        Self {
            case,
            task,
            sentence,
            execute_command_sentence: sentence,
        }
    }
}

#[tokio::test]
async fn a_task_identifier_is_judged_by_its_form_before_it_is_resolved() {
    let router = service();
    let cluster = "sentenceforms";
    create_cluster(&router, cluster, "fixture").await;

    let blank = "Task can not be blank.";
    let invalid = "Task Identifier is invalid";
    let separators = "Invalid identifier: Unexpected number of separators";
    let id = "5a4b3c2d1e0f49a8b7c6d5e4f3a2b1c0";

    let rows: [FormRow; 10] = [
        FormRow::shared("an empty identifier", String::new(), blank),
        FormRow::shared("a single space", " ".to_string(), blank),
        FormRow::shared("a tab and a newline", "\t\n".to_string(), blank),
        // The ARN form of the member is an ARN of a TASK: an ARN of another resource of
        // this service is neither form, however the segment it ends in is spelled.
        FormRow::shared(
            "this service's ARN of a container instance",
            format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:container-instance/{cluster}/{id}"),
            invalid,
        ),
        FormRow::shared(
            "this service's ARN of a cluster",
            format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:cluster/{cluster}"),
            invalid,
        ),
        // The LENGTH of an id is not its whole form: an id Amazon ECS mints is a UUID.
        FormRow::shared(
            "the simple id length in characters no id holds",
            "z".repeat(32),
            invalid,
        ),
        FormRow::shared(
            "the hyphenated id length without the hyphens",
            format!("{id}abcd"),
            invalid,
        ),
        FormRow::shared(
            "an identifier divided into four segments",
            format!("{cluster}/extra/{id}/tail"),
            separators,
        ),
        FormRow::shared(
            "this service's task ARN with a segment too many",
            format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:task/{cluster}/extra/{id}"),
            separators,
        ),
        FormRow {
            case: "an id of neither length a task id has",
            task: id.chars().take(31).collect(),
            sentence: "taskId length should be one of [32,36]",
            execute_command_sentence: "task length should be one of [32,36]",
        },
    ];

    for row in &rows {
        for operation in ["StopTask", "ExecuteCommand"] {
            let case = format!("{operation}: {}", row.case);
            let expected = match operation {
                "ExecuteCommand" => row.execute_command_sentence,
                _ => row.sentence,
            };
            let mut request = json!({ "cluster": cluster, "task": row.task.clone() });
            if operation == "ExecuteCommand" {
                request["command"] = json!("/bin/sh");
                request["interactive"] = json!(true);
            }
            let (code, message) = refusal(&router, operation, request, &case).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (INVALID_PARAMETER, expected),
                "case {case:?}: expected the sentence this form earns, got {code:?} with \
                 {message:?}"
            );
        }
    }

    // The control: a value whose form IS a task identifier's is RESOLVED, and refused for what
    // resolution found — which is what makes every row above attributable to the form.
    for (operation, found) in [
        ("StopTask", "The referenced task was not found"),
        (
            "ExecuteCommand",
            "The specified task was not found. Specify a valid task ID and try again.",
        ),
    ] {
        for (form, task) in [
            ("the simple form", id.to_string()),
            (
                "the hyphenated form",
                "5a4b3c2d-1e0f-49a8-b7c6-d5e4f3a2b1c0".to_string(),
            ),
            (
                "the ARN form",
                format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:task/{cluster}/{id}"),
            ),
        ] {
            let case = format!("{operation}: {form}, naming no task");
            let mut request = json!({ "cluster": cluster, "task": task });
            if operation == "ExecuteCommand" {
                request["command"] = json!("/bin/sh");
                request["interactive"] = json!(true);
            }
            let (code, message) = refusal(&router, operation, request, &case).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (INVALID_PARAMETER, found),
                "case {case:?}: expected the refusal resolution found, got {code:?} with \
                 {message:?}"
            );
        }
    }
}
