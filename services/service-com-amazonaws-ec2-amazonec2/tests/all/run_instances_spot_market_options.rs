// SPDX-License-Identifier: CC0-1.0

//! The PURCHASE OPTION a `RunInstances` names, and the two launch refusals whose wording is
//! part of their contract — end to end over the wire the service speaks (`ec2Query`, through
//! the shared [`super::ec2_query`] harness).
//!
//! Three rules, each asked of a SET of launches rather than of one recorded call:
//!
//! 1. THE MARKET — "describes the market (purchasing) option for the instances"
//!    (`RunInstancesRequest$InstanceMarketOptions`): a launch that names the `spot` market is
//!    placed as a Spot Instance, so Amazon EC2 mints the Spot Instance request it was placed
//!    by and every instance of the launch names that request
//!    (`Instance$SpotInstanceRequestId`) and reports the `spot` member of
//!    `InstanceLifecycleType`. The request is a Spot Instance request of the account like any
//!    other — `DescribeSpotInstanceRequests` reports it `active` / `fulfilled` naming the
//!    instance it launched, and `CancelSpotInstanceRequests` cancels it while that instance
//!    keeps running. A launch that names no market options, or the on-demand market, mints no
//!    request and reports no lifecycle at all. The same fact reaches the machine itself: its
//!    metadata service publishes the purchase option at
//!    `/latest/meta-data/instance-life-cycle`, on every instance, while the interruption
//!    notice categories under `/latest/meta-data/spot/` stay absent on a healthy one.
//! 2. THE REUSED CLIENT TOKEN — a launch that replays a `ClientToken` with any other launch
//!    parameters is refused `IdempotentParameterMismatch` in AWS's own fixed sentence, which
//!    interpolates nothing from the request.
//! 3. THE ROOT VOLUME TOO SMALL FOR HIBERNATION — a hibernation-enabled launch whose
//!    encrypted root volume could not hold the memory it would have to store is refused
//!    `UnsupportedHibernationConfiguration` in AWS's own fixed sentence, equally with no
//!    variable part.
//!
//! Nothing here waits a fixed time: a launch owes its guest's boot and its instance's
//! `running` at stored instants, so each case LOOKS AGAIN until the condition holds or a
//! generous deadline passes, and no assertion is made about elapsed time.

use std::time::{Duration, Instant};

use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, ImageSpec, TRANSITION_DELAY};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{
    call, described_instance_type, element, elements, error_code, error_message, filters, indexed,
    reported_instance_type_member,
};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The link-local address every documented metadata read of an instance is addressed to.
const METADATA: &str = "http://169.254.169.254";

/// The metadata path that publishes an instance's purchase option.
const LIFECYCLE_PATH: &str = "/latest/meta-data/instance-life-cycle";

/// The category the metadata index names it by, which is how a program that walks the tree
/// finds it.
const LIFECYCLE_CATEGORY: &str = "instance-life-cycle";

/// The two interruption-notice paths a Spot Instance's guest watches: "the action … when a
/// Spot Instance is interrupted" and the time it is interrupted at. A healthy machine has no
/// notice, so its metadata service publishes neither.
const INSTANCE_ACTION_PATH: &str = "/latest/meta-data/spot/instance-action";
const TERMINATION_TIME_PATH: &str = "/latest/meta-data/spot/termination-time";

/// The statuses a metadata read is answered with: the value served, and the category this
/// machine publishes no value at.
const SERVED: &str = "200";
const NOT_FOUND: &str = "404";

/// The `InstanceLifecycleType` member a Spot Instance reports, and the purchase option its
/// metadata service publishes for one that is not a Spot Instance.
const LIFECYCLE_SPOT: &str = "spot";
const LIFECYCLE_ON_DEMAND: &str = "on-demand";

/// The sentence EC2 answers beside `IdempotentParameterMismatch` for a reused launch token,
/// spelled out here rather than read from the crate, so the suite asserts the CONTRACT and not
/// whatever the handler happens to say. Fixed text end to end: it names nothing of the request.
const REUSED_TOKEN_MESSAGE: &str = "Arguments on this idempotent request are inconsistent with \
                                    arguments used in previous request(s).";

/// The sentence EC2 answers beside `UnsupportedHibernationConfiguration` when the root device
/// could not hold the instance's RAM, spelled out for the same reason and equally fixed.
const ROOT_VOLUME_TOO_SMALL_MESSAGE: &str =
    "The root device does not have the disk space required for hibernation. Increase the root \
     device volume size so that it has enough free space to accommodate the total RAM for your \
     instance type and your expected volume usage, and try again.";

/// How long a case keeps asking for a guest to come up, and how often it looks. Generous on
/// purpose — many times the span a launch owes its boot — so no case depends on how fast the
/// host runs.
const POLL_DEADLINE: Duration = Duration::from_secs(120);

/// One `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// Store one AMI and answer its id, through the store's own writer.
fn seed_image(engine: &engine::InMemoryEngine, name: &str) -> String {
    engine.state::<Ec2State>().lock().insert_image(ImageSpec {
        name: name.to_string(),
        description: "the market-options suite's image".to_string(),
        ..ImageSpec::default()
    })
}

/// The root device name of a seeded image, which a block device mapping has to name to define
/// the launch's ROOT volume.
fn root_device(engine: &engine::InMemoryEngine, image_id: &str) -> String {
    engine
        .state::<Ec2State>()
        .lock()
        .images
        .get(image_id)
        .and_then(|image| image.root_device_name.clone())
        .unwrap_or_else(|| panic!("the seeded image {image_id} must report a root device"))
}

/// One call that must answer 200, and the body it answered.
async fn ok(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One `RunInstances` of a single instance from `image_id`, with `extra` beside it.
async fn launch(
    router: &MultiServiceRouter,
    image_id: &str,
    instance_type: &str,
    extra: &[(String, String)],
) -> (u16, String) {
    let mut params = vec![
        p("ImageId", image_id),
        p("InstanceType", instance_type),
        p("MinCount", "1"),
        p("MaxCount", "1"),
    ];
    params.extend_from_slice(extra);
    call(router, REGION, "RunInstances", &params).await
}

/// How many instances the account holds, so a row can assert that a refused launch created
/// none.
async fn held_instances(router: &MultiServiceRouter, case: &str) -> usize {
    let body = ok(router, case, "DescribeInstances", &[]).await;
    elements(&body, "instanceId").len()
}

/// The members of the one Spot Instance request `request_id` names, as
/// `DescribeSpotInstanceRequests` reports them.
async fn described_request(
    router: &MultiServiceRouter,
    case: &str,
    request_id: &str,
) -> ReportedRequest {
    let body = ok(
        router,
        case,
        "DescribeSpotInstanceRequests",
        &indexed("SpotInstanceRequestId", &[request_id]),
    )
    .await;
    let parsed = super::wire::document(case, &body);
    let item = parsed
        .descendants()
        .find(|node| {
            node.is_element() && super::wire::child_text(*node, "spotInstanceRequestId").is_some()
        })
        .unwrap_or_else(|| panic!("case {case:?}: the request must be reported: {body}"));
    ReportedRequest {
        state: super::wire::child_text(item, "state").unwrap_or_default(),
        status_code: super::wire::child(item, "status")
            .and_then(|status| super::wire::child_text(status, "code"))
            .unwrap_or_default(),
        instance_id: super::wire::child_text(item, "instanceId"),
        request_type: super::wire::child_text(item, "type"),
        interruption_behavior: super::wire::child_text(item, "instanceInterruptionBehavior"),
        spot_price: super::wire::child_text(item, "spotPrice"),
        launched_zone: super::wire::child_text(item, "launchedAvailabilityZone"),
        launch_image_id: super::wire::child(item, "launchSpecification")
            .and_then(|launch| super::wire::child_text(launch, "imageId")),
        launch_instance_type: super::wire::child(item, "launchSpecification")
            .and_then(|launch| super::wire::child_text(launch, "instanceType")),
    }
}

/// What one reported Spot Instance request carries, as the rows assert it.
#[derive(Debug)]
struct ReportedRequest {
    state: String,
    status_code: String,
    instance_id: Option<String>,
    request_type: Option<String>,
    interruption_behavior: Option<String>,
    spot_price: Option<String>,
    launched_zone: Option<String>,
    launch_image_id: Option<String>,
    launch_instance_type: Option<String>,
}

/// What the account's own report of `instance_id` says about its purchase option, as
/// `(InstanceLifecycle, SpotInstanceRequestId, Placement.AvailabilityZone, state)`.
async fn described_instance(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
) -> (Option<String>, Option<String>, String, String) {
    let body = ok(
        router,
        case,
        "DescribeInstances",
        &indexed("InstanceId", &[instance_id]),
    )
    .await;
    let parsed = super::wire::document(case, &body);
    let item = parsed
        .descendants()
        .find(|node| {
            node.is_element()
                && node.tag_name().name() == "item"
                && super::wire::child_text(*node, "instanceId").as_deref() == Some(instance_id)
        })
        .unwrap_or_else(|| panic!("case {case:?}: {instance_id} must be reported: {body}"));
    (
        super::wire::child_text(item, "instanceLifecycle"),
        super::wire::child_text(item, "spotInstanceRequestId"),
        super::wire::child(item, "placement")
            .and_then(|placement| super::wire::child_text(placement, "availabilityZone"))
            .unwrap_or_default(),
        super::wire::child(item, "instanceState")
            .and_then(|state| super::wire::child_text(state, "name"))
            .unwrap_or_default(),
    )
}

/// Look again until the guest of `instance_id` can run a program at all.
async fn until_the_guest_is_up(engine: &engine::InMemoryEngine, case: &str, instance_id: &str) {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let up = {
            let state = ec2::state::service_state(engine).expect("the EC2 store");
            let mut store = state.lock();
            store.materialize_due_transitions();
            store.instance_guest_is_up(instance_id)
        };
        if up {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the guest of {instance_id} never came up"
        );
        tokio::time::sleep(TRANSITION_DELAY / 10).await;
    }
}

/// Run `script` in the guest of `instance_id` and answer the lines it wrote, the run having to
/// succeed.
fn in_guest(
    engine: &engine::InMemoryEngine,
    case: &str,
    instance_id: &str,
    script: &str,
) -> Vec<String> {
    let state = ec2::state::service_state(engine).expect("the EC2 store");
    let mut store = state.lock();
    let run = store
        .run_in_instance_guest(instance_id, &[script.to_string()])
        .unwrap_or_else(|| panic!("case {case:?}: the guest of {instance_id} must run a program"));
    assert_eq!(
        run.status, 0,
        "case {case:?}: expected the probe to succeed, got status {} with errors {:?} and \
         output {:?}",
        run.status, run.errors, run.output
    );
    run.output
}

/// The probe a client reads one metadata path with: an IMDSv2 session token, the read
/// presenting it with the response code asked for after a marker of the script's own, and the
/// two told apart by the shell's parameter expansion.
fn probe(path: &str) -> String {
    format!(
        "TOKEN=$(curl -s -X PUT -H \"x-aws-ec2-metadata-token-ttl-seconds: 21600\" \
         {METADATA}/latest/api/token)\n\
         ANSWERED=$(curl -s -w \"__http%{{http_code}}\" \
         -H \"x-aws-ec2-metadata-token: $TOKEN\" {METADATA}{path})\n\
         echo \"VALUE ${{ANSWERED%__http*}}\"\n\
         echo \"STATUS ${{ANSWERED##*__http}}\"\n"
    )
}

/// The probe that reads the metadata INDEX, which lists the categories the machine publishes a
/// value for.
fn index_probe() -> String {
    format!(
        "TOKEN=$(curl -s -X PUT -H \"x-aws-ec2-metadata-token-ttl-seconds: 21600\" \
         {METADATA}/latest/api/token)\n\
         curl -s -H \"x-aws-ec2-metadata-token: $TOKEN\" {METADATA}/latest/meta-data/\n"
    )
}

/// What the marker named `marker` carries in what the probe wrote.
fn marked(case: &str, written: &[String], marker: &str) -> String {
    written
        .iter()
        .find_map(|line| line.strip_prefix(&format!("{marker} ")))
        .map(str::to_string)
        .unwrap_or_else(|| panic!("case {case:?}: the probe wrote no {marker} line, only {written:?}"))
}

/// Read `path` inside the guest of `instance_id`, as `(the value, the status it was answered
/// with)`.
fn read_in_guest(
    engine: &engine::InMemoryEngine,
    case: &str,
    instance_id: &str,
    path: &str,
) -> (String, String) {
    let case = format!("{case}, reading {path}");
    let written = in_guest(engine, &case, instance_id, &probe(path));
    (
        marked(&case, &written, "VALUE"),
        marked(&case, &written, "STATUS"),
    )
}

/// One row of the market table: the `InstanceMarketOptions` a launch names, and the Spot
/// request it then has to have been placed by.
struct Market {
    /// What the row is called in every assertion of it.
    case: &'static str,
    /// The market-option parameters the launch carries.
    options: &'static [(&'static str, &'static str)],
    /// The Spot request the launch must have minted, as
    /// `(Type, InstanceInterruptionBehavior, SpotPrice)` — `None` for a launch that is not a
    /// Spot launch at all.
    spot: Option<(&'static str, &'static str, Option<&'static str>)>,
}

/// RULE 1: the market a launch names decides whether it is a Spot launch, which Spot request
/// placed it, and what the instance — and the machine itself — reports about its purchase
/// option.
///
/// The rows span the member being absent, naming the on-demand market, naming the Spot market
/// with no options at all, and naming it with each of the Spot options that reach the request:
/// the request type, the interruption behaviour and the maximum price.
#[tokio::test]
async fn a_launch_is_placed_in_the_market_its_instance_market_options_names() {
    let (router, engine) = super::ec2_query::emulator();
    let image_id = seed_image(&engine, "market-options");

    let rows: [Market; 6] = [
        Market {
            case: "a launch naming no market options at all",
            options: &[],
            spot: None,
        },
        Market {
            case: "a launch naming the on-demand market",
            options: &[("InstanceMarketOptions.MarketType", "on-demand")],
            spot: None,
        },
        Market {
            case: "a launch naming the spot market and no options",
            options: &[("InstanceMarketOptions.MarketType", "spot")],
            spot: Some(("one-time", "terminate", None)),
        },
        Market {
            case: "a one-time spot launch that terminates on interruption",
            options: &[
                ("InstanceMarketOptions.MarketType", "spot"),
                ("InstanceMarketOptions.SpotOptions.SpotInstanceType", "one-time"),
                (
                    "InstanceMarketOptions.SpotOptions.InstanceInterruptionBehavior",
                    "terminate",
                ),
            ],
            spot: Some(("one-time", "terminate", None)),
        },
        Market {
            case: "a persistent spot launch that stops on interruption",
            options: &[
                ("InstanceMarketOptions.MarketType", "spot"),
                ("InstanceMarketOptions.SpotOptions.SpotInstanceType", "persistent"),
                (
                    "InstanceMarketOptions.SpotOptions.InstanceInterruptionBehavior",
                    "stop",
                ),
            ],
            spot: Some(("persistent", "stop", None)),
        },
        Market {
            case: "a spot launch naming a maximum price",
            options: &[
                ("InstanceMarketOptions.MarketType", "spot"),
                ("InstanceMarketOptions.SpotOptions.MaxPrice", "0.123400"),
            ],
            spot: Some(("one-time", "terminate", Some("0.123400"))),
        },
    ];

    // The instances this table launched, and the request each was placed by, so the filter
    // below can be asserted over the whole account rather than one row.
    let mut spot_instances: Vec<(String, String)> = Vec::new();
    let mut on_demand_instances: Vec<String> = Vec::new();

    for row in &rows {
        let case = row.case;
        let extra: Vec<(String, String)> = row
            .options
            .iter()
            .map(|(name, value)| p(name, *value))
            .collect();
        let (status, body) = launch(&router, &image_id, "m5.large", &extra).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the launch must be served, got {status} with body {body}"
        );
        let instance_id = element(&body, "instanceId")
            .unwrap_or_else(|| panic!("case {case:?}: the launch reported no instance: {body}"));

        // The launch's OWN envelope reports the purchase option, which is where a client that
        // only ever makes one call reads it.
        let answered_lifecycle = element(&body, "instanceLifecycle");
        let answered_request = element(&body, "spotInstanceRequestId");
        // And so does the account's report of the instance, off the same record.
        let (lifecycle, request_id, zone, _state) =
            described_instance(&router, case, &instance_id).await;
        assert_eq!(
            answered_lifecycle.as_deref(),
            lifecycle.as_deref(),
            "case {case:?}: the launch and the instance report must agree about the lifecycle"
        );
        assert_eq!(
            answered_request.as_deref(),
            request_id.as_deref(),
            "case {case:?}: the launch and the instance report must agree about the request"
        );

        match row.spot {
            None => {
                assert_eq!(
                    (lifecycle.as_deref(), request_id.as_deref()),
                    (None, None),
                    "case {case:?}: an on-demand launch must report no lifecycle and no Spot \
                     request"
                );
                on_demand_instances.push(instance_id.clone());
            }
            Some((request_type, behavior, max_price)) => {
                assert_eq!(
                    lifecycle.as_deref(),
                    Some(LIFECYCLE_SPOT),
                    "case {case:?}: a spot launch's instance must report the spot lifecycle"
                );
                let request_id = request_id.unwrap_or_else(|| {
                    panic!("case {case:?}: a spot launch's instance must name its Spot request")
                });
                // The request is a Spot Instance request of the ACCOUNT: describable, and
                // already fulfilled by the launch that placed it.
                let reported = described_request(&router, case, &request_id).await;
                assert_eq!(
                    (reported.state.as_str(), reported.status_code.as_str()),
                    ("active", "fulfilled"),
                    "case {case:?}: the launch's request must be fulfilled, got {reported:?}"
                );
                assert_eq!(
                    reported.instance_id.as_deref(),
                    Some(instance_id.as_str()),
                    "case {case:?}: the request must name the instance it launched, got \
                     {reported:?}"
                );
                assert_eq!(
                    (
                        reported.request_type.as_deref(),
                        reported.interruption_behavior.as_deref(),
                        reported.spot_price.as_deref(),
                    ),
                    (Some(request_type), Some(behavior), max_price),
                    "case {case:?}: the request must carry the terms the launch asked for, got \
                     {reported:?}"
                );
                assert_eq!(
                    reported.launched_zone.as_deref(),
                    Some(zone.as_str()),
                    "case {case:?}: the request must name the zone the instance was placed in, \
                     got {reported:?}"
                );
                assert_eq!(
                    (
                        reported.launch_image_id.as_deref(),
                        reported.launch_instance_type.as_deref(),
                    ),
                    (Some(image_id.as_str()), Some("m5.large")),
                    "case {case:?}: the request's launch specification must be the launch it \
                     placed, got {reported:?}"
                );
                spot_instances.push((instance_id.clone(), request_id));
            }
        }
    }

    // "instance-lifecycle - Indicates whether this is a Spot Instance"
    // (`DescribeInstancesRequest$Filters`): the filter selects exactly the instances the spot
    // launches minted, and none of the on-demand ones.
    let body = ok(
        &router,
        "the spot lifecycle filter",
        "DescribeInstances",
        &filters(&[("instance-lifecycle", &[LIFECYCLE_SPOT])]),
    )
    .await;
    let selected = elements(&body, "instanceId");
    for (instance_id, _) in &spot_instances {
        assert!(
            selected.contains(instance_id),
            "the lifecycle filter must select the spot instance {instance_id}, got {selected:?}"
        );
    }
    for instance_id in &on_demand_instances {
        assert!(
            !selected.contains(instance_id),
            "the lifecycle filter must not select the on-demand instance {instance_id}, got \
             {selected:?}"
        );
    }

    // "Canceling a Spot Instance request does not terminate running Spot Instances associated
    // with the request" (`CancelSpotInstanceRequests`): the request is cancelled and reports
    // that its instance is still running, and the instance keeps the spot lifecycle.
    let (instance_id, request_id) = spot_instances
        .first()
        .cloned()
        .expect("the table must have placed at least one spot launch");
    let case = "cancelling a launch's own Spot request";
    let body = ok(
        &router,
        case,
        "CancelSpotInstanceRequests",
        &indexed("SpotInstanceRequestId", &[request_id.as_str()]),
    )
    .await;
    assert_eq!(
        element(&body, "state").as_deref(),
        Some("cancelled"),
        "case {case:?}: the cancellation must report the request cancelled, got {body}"
    );
    let reported = described_request(&router, case, &request_id).await;
    assert_eq!(
        (reported.state.as_str(), reported.status_code.as_str()),
        ("cancelled", "request-canceled-and-instance-running"),
        "case {case:?}: a cancelled request whose instance runs on must say so, got {reported:?}"
    );
    let (lifecycle, named_request, _zone, state) =
        described_instance(&router, case, &instance_id).await;
    assert_eq!(
        (lifecycle.as_deref(), named_request.as_deref()),
        (Some(LIFECYCLE_SPOT), Some(request_id.as_str())),
        "case {case:?}: the instance must keep naming the cancelled request and the spot \
         lifecycle"
    );
    // "Canceling a Spot Instance request does not terminate running Spot Instances": the
    // instance is where the clock left it — still coming up, or up — and on neither path on
    // its way out.
    assert!(
        state == "pending" || state == "running",
        "case {case:?}: the instance must still be running, got state {state:?}"
    );
}

/// One row of the guest table: the market a launch names, and the purchase option the machine
/// it mints must then publish to its own guest.
struct Bought {
    /// What the row is called in every assertion of it.
    case: &'static str,
    /// The market-option parameters the launch carries.
    options: &'static [(&'static str, &'static str)],
    /// The purchase option the guest must read at the metadata service.
    published: &'static str,
}

/// RULE 1, inside the machine: an instance's own metadata service publishes the purchase
/// option it was bought on, on every instance, and publishes no interruption notice for a
/// healthy one.
///
/// Two rows — a Spot launch and an on-demand one — so both halves of the published value are
/// read, and the index is asserted to name the category either way.
#[tokio::test]
async fn a_guest_reads_the_purchase_option_its_own_instance_was_bought_on() {
    let (router, engine) = super::ec2_query::emulator();
    let image_id = seed_image(&engine, "market-options-guest");

    // (the case, the market options the launch names, the purchase option the guest must read)
    let rows: [Bought; 2] = [
        Bought {
            case: "a spot launch",
            options: &[("InstanceMarketOptions.MarketType", "spot")],
            published: LIFECYCLE_SPOT,
        },
        Bought {
            case: "an on-demand launch",
            options: &[],
            published: LIFECYCLE_ON_DEMAND,
        },
    ];

    for Bought {
        case,
        options,
        published,
    } in rows
    {
        let extra: Vec<(String, String)> = options
            .iter()
            .map(|(name, value)| p(name, *value))
            .collect();
        let (status, body) = launch(&router, &image_id, "t3.micro", &extra).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the launch must be served, got {status} with body {body}"
        );
        let instance_id = element(&body, "instanceId")
            .unwrap_or_else(|| panic!("case {case:?}: the launch reported no instance: {body}"));
        until_the_guest_is_up(&engine, case, &instance_id).await;

        let read = read_in_guest(&engine, case, &instance_id, LIFECYCLE_PATH);
        assert_eq!(
            read,
            (published.to_string(), SERVED.to_string()),
            "case {case:?}: expected the guest to read {published:?} served, got {read:?}"
        );
        // The index names the category, which is how a program that walks the tree finds it.
        let listed = in_guest(&engine, case, &instance_id, &index_probe());
        assert!(
            listed.contains(&LIFECYCLE_CATEGORY.to_string()),
            "case {case:?}: the index must name {LIFECYCLE_CATEGORY}, got {listed:?}"
        );
        // And a healthy machine has been given no interruption notice, so neither notice
        // path publishes anything — on the Spot Instance as much as on the on-demand one.
        for path in [INSTANCE_ACTION_PATH, TERMINATION_TIME_PATH] {
            let read = read_in_guest(&engine, case, &instance_id, path);
            assert_eq!(
                read,
                (String::new(), NOT_FOUND.to_string()),
                "case {case:?}: a healthy machine must publish nothing at {path}, got {read:?}"
            );
        }
    }
}

/// RULE 1, over a caller's OWN network: a maximum price below the Spot price the service
/// publishes leaves the request `open` carrying `price-too-low` and launches nothing, while the
/// same launch specification with no maximum price is fulfilled and launches an instance that
/// comes up.
///
/// The same rule the price table of [`super::spot_request_admission_and_pricing`] asserts over
/// the default network, asked here of a launch specification placed in a VPC, subnet and
/// security group the CALLER created — the shape a client's own request takes — and in a zone
/// that is NOT the Region's first, because "a subnet is in one Availability Zone"
/// (`Subnet$AvailabilityZone`): the zone a specification that names a subnet places its
/// instance in is that subnet's, so the price its maximum is judged against is that zone's
/// published price, which the rows read through `DescribeSpotPriceHistory` rather than write.
#[tokio::test]
async fn a_bid_below_the_published_price_settles_in_a_callers_own_network() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "an under-bid request in the caller's own VPC";

    // The zone the caller places its subnet in: the Region's LAST, so a judgement made against
    // the Region's first zone instead of the subnet's would read another zone's price.
    let body = ok(&router, case, "DescribeAvailabilityZones", &[]).await;
    let zones = elements(&body, "zoneName");
    let zone = zones
        .last()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the Region must publish a zone: {body}"));
    assert!(
        zones.len() > 1 && zones.first() != Some(&zone),
        "case {case:?}: the Region must publish more than one zone, got {zones:?}"
    );

    // The caller's own network: a VPC, a subnet of it in that zone and a security group in it.
    let body = ok(
        &router,
        case,
        "CreateVpc",
        &[p("CidrBlock", "10.181.0.0/16")],
    )
    .await;
    let vpc_id = element(&body, "vpcId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateVpc reported no VPC: {body}"));
    let body = ok(
        &router,
        case,
        "CreateSubnet",
        &[
            p("VpcId", vpc_id.clone()),
            p("CidrBlock", "10.181.1.0/24"),
            p("AvailabilityZone", zone.clone()),
        ],
    )
    .await;
    let subnet_id = element(&body, "subnetId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateSubnet reported no subnet: {body}"));
    assert_eq!(
        element(&body, "availabilityZone").as_deref(),
        Some(zone.as_str()),
        "case {case:?}: the subnet must be in the zone it was created in: {body}"
    );
    let body = ok(
        &router,
        case,
        "CreateSecurityGroup",
        &[
            p("VpcId", vpc_id.clone()),
            p("GroupName", "market-options-suite-group"),
            p("GroupDescription", "the market-options suite group"),
        ],
    )
    .await;
    let group_id = element(&body, "groupId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateSecurityGroup reported no group: {body}"));
    // An image of the published catalog, which is what a client resolves and launches from.
    let body = ok(&router, case, "DescribeImages", &[]).await;
    let image_id = elements(&body, "imageId")
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the account must publish an AMI: {body}"));

    // The price in force for the type in that zone, read through the operation that owns it.
    let mut price_params = indexed("InstanceType", &["t3.micro"]);
    price_params.extend(indexed("ProductDescription", &["Linux/UNIX"]));
    price_params.extend(filters(&[("availability-zone", &[zone.as_str()])]));
    price_params.push(p("MaxResults", "1"));
    let body = ok(&router, case, "DescribeSpotPriceHistory", &price_params).await;
    let market: f64 = elements(&body, "spotPrice")
        .first()
        .and_then(|price| price.parse().ok())
        .unwrap_or_else(|| panic!("case {case:?}: the history must price t3.micro: {body}"));
    assert!(
        market > 0.001,
        "case {case:?}: the published price must be above the bid below, got {market}"
    );

    // (the case, the maximum price the request names, whether it must be fulfilled) — the
    // maximum spans the published price of the SUBNET's zone: just below it, exactly it, and
    // the request that names none at all, which pays the current price and is never priced out.
    let just_below = format!("{:.6}", market - 0.0001);
    let at_the_price = format!("{market:.6}");
    let rows: [(&str, Option<&str>, bool); 4] = [
        ("a maximum far below the published price", Some("0.001000"), false),
        ("a maximum just below the published price", Some(&just_below), false),
        ("a maximum exactly at the published price", Some(&at_the_price), true),
        ("no maximum price at all", None, true),
    ];

    for (row, maximum, fulfilled) in rows {
        let mut params = vec![
            p("Type", "one-time"),
            p("InstanceCount", "1"),
            p("LaunchSpecification.ImageId", image_id.clone()),
            p("LaunchSpecification.InstanceType", "t3.micro"),
            p("LaunchSpecification.SubnetId", subnet_id.clone()),
            p("LaunchSpecification.SecurityGroupId.1", group_id.clone()),
        ];
        if let Some(maximum) = maximum {
            params.push(p("SpotPrice", maximum));
        }
        let body = ok(&router, row, "RequestSpotInstances", &params).await;
        let request_id = element(&body, "spotInstanceRequestId")
            .unwrap_or_else(|| panic!("case {row:?}: the call must report its request: {body}"));

        // The evaluation is work the CLOCK owes, so the condition is looked at AGAIN in a loop
        // rather than waited out.
        let deadline = Instant::now() + POLL_DEADLINE;
        let settled = loop {
            let reported = described_request(&router, row, &request_id).await;
            if reported.status_code != "pending-evaluation" {
                break reported;
            }
            assert!(
                Instant::now() < deadline,
                "case {row:?}: {request_id} must be evaluated, last read {reported:?}"
            );
            tokio::time::sleep(TRANSITION_DELAY / 10).await;
        };
        if fulfilled {
            assert_eq!(
                (settled.state.as_str(), settled.status_code.as_str()),
                ("active", "fulfilled"),
                "case {row:?}: a request naming no maximum must be fulfilled, got {settled:?}"
            );
            let instance_id = settled.instance_id.clone().unwrap_or_else(|| {
                panic!("case {row:?}: a fulfilled request must name its instance: {settled:?}")
            });
            // The zone it was launched in is the zone of the subnet the specification named,
            // which is the zone whose price the maximum above was weighed against.
            assert_eq!(
                settled.launched_zone.as_deref(),
                Some(zone.as_str()),
                "case {row:?}: the request must launch in its subnet's zone, got {settled:?}"
            );
            // And the instance it launched comes up, which is the launch really happening
            // rather than an id reported for one.
            let deadline = Instant::now() + POLL_DEADLINE;
            loop {
                let (_lifecycle, _request, _zone, state) =
                    described_instance(&router, row, &instance_id).await;
                if state == "running" {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "case {row:?}: {instance_id} must reach running, last read {state:?}"
                );
                tokio::time::sleep(TRANSITION_DELAY / 10).await;
            }
            continue;
        }
        assert_eq!(
            (settled.state.as_str(), settled.status_code.as_str()),
            ("open", "price-too-low"),
            "case {row:?}: a maximum below {market} must leave the request open and priced out, \
             got {settled:?}"
        );
        assert_eq!(
            settled.instance_id, None,
            "case {row:?}: a request that was never fulfilled must launch no instance"
        );
    }
}

/// RULE 2: a `ClientToken` replayed with any other launch parameters is refused
/// `IdempotentParameterMismatch` in AWS's fixed sentence, and launches nothing.
///
/// The rows span the member that differs — the instance type, the count, the AMI, the user
/// data and a member the first launch did not carry at all — so the refusal is asserted over
/// the whole launch rather than over one member, and the sentence is asserted whole because it
/// has no variable part.
#[tokio::test]
async fn a_reused_client_token_is_refused_in_awss_own_sentence() {
    let (router, engine) = super::ec2_query::emulator();
    let image_id = seed_image(&engine, "market-options-token");
    let other_image = seed_image(&engine, "market-options-token-other");

    let token = "market-options-suite-token";
    let spelled_out = |extra: &[(&str, String)]| -> Vec<(String, String)> {
        let mut params = vec![
            p("ClientToken", token),
            p("ImageId", image_id.clone()),
            p("MinCount", "1"),
            p("MaxCount", "1"),
            p("InstanceType", "t3.micro"),
            p("UserData", "IyEvYmluL3No"),
        ];
        for (name, value) in extra {
            if let Some(slot) = params.iter_mut().find(|(held, _)| held == name) {
                slot.1 = value.clone();
            } else {
                params.push(p(name, value.clone()));
            }
        }
        params
    };

    let first = spelled_out(&[]);
    let body = ok(&router, "the first launch", "RunInstances", &first).await;
    let reservation = element(&body, "reservationId")
        .unwrap_or_else(|| panic!("the first launch must report its reservation: {body}"));
    let after_first = held_instances(&router, "the first launch").await;

    // (case, the member of the launch that differs under the same token)
    let rows: Vec<(&str, Vec<(&str, String)>)> = vec![
        ("another instance type", vec![("InstanceType", "m5.large".to_string())]),
        ("another count", vec![("MaxCount", "2".to_string())]),
        ("other user data", vec![("UserData", "IyEvYmluL2Jhc2g=".to_string())]),
        ("another AMI", vec![("ImageId", other_image.clone())]),
        (
            "a member the first launch did not carry at all",
            vec![("EbsOptimized", "true".to_string())],
        ),
        (
            "another market to buy it in",
            vec![("InstanceMarketOptions.MarketType", "spot".to_string())],
        ),
    ];

    for (case, difference) in rows {
        let (status, body) = call(&router, REGION, "RunInstances", &spelled_out(&difference)).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "IdempotentParameterMismatch"),
            "case {case:?}: a token replayed with other parameters must be refused, got \
             {status} with body {body}"
        );
        assert_eq!(
            error_message(&body),
            REUSED_TOKEN_MESSAGE,
            "case {case:?}: expected AWS's fixed sentence for the class, got body {body}"
        );
        assert_eq!(
            held_instances(&router, case).await,
            after_first,
            "case {case:?}: a refused replay must launch nothing"
        );
    }

    // The same launch under the same token is still that launch, answered with its reservation.
    let body = ok(&router, "the replay", "RunInstances", &first).await;
    assert_eq!(
        element(&body, "reservationId").as_deref(),
        Some(reservation.as_str()),
        "a replay of the same launch must answer the reservation the token minted, got {body}"
    );
}

/// RULE 3: a hibernation-enabled launch whose encrypted root volume could not hold the memory
/// it would have to store is refused `UnsupportedHibernationConfiguration` in AWS's fixed
/// sentence, and creates nothing.
///
/// The rows span the size against the memory of three types with different amounts of it —
/// each on the published bound (a volume exactly the size of the memory, which has nothing
/// left for what the instance boots from), below it, and above it, where the launch is served
/// instead.
#[tokio::test]
async fn a_root_volume_too_small_for_hibernation_is_refused_in_awss_own_sentence() {
    let (router, engine) = super::ec2_query::emulator();
    let image_id = seed_image(&engine, "market-options-hibernation");
    let device = root_device(&engine, &image_id);

    // (the instance type, its published memory in whole GiB) — read from the catalog through
    // `DescribeInstanceTypes`, so no row writes a memory size of its own.
    let mut types: Vec<(&str, i64)> = Vec::new();
    for instance_type in ["m5.large", "m5.xlarge", "m5.2xlarge"] {
        let body = described_instance_type(instance_type, &router, REGION, instance_type).await;
        let mib = reported_instance_type_member(instance_type, &body, &["memoryInfo", "sizeInMiB"])
            .and_then(|value| value.parse::<i64>().ok())
            .unwrap_or_else(|| panic!("{instance_type} must publish its memory size: {body}"));
        types.push((
            instance_type,
            mib.div_euclid(1_024) + i64::from(mib % 1_024 != 0),
        ));
    }

    // The size the AMI's own root volume has, which is the smallest a launch may size it at:
    // a mapping cannot shrink the volume below what the image occupies.
    let smallest = 8;
    for (instance_type, memory_gib) in types {
        // The sizes around the published bound: the smallest the image allows, one short of
        // the memory, exactly the memory (which leaves nothing for what the instance boots
        // from) and one above it.
        let mut sizes = vec![smallest, memory_gib - 1, memory_gib, memory_gib + 1];
        sizes.retain(|size| *size >= smallest);
        sizes.dedup();
        for size_gib in sizes {
            let case = format!(
                "hibernation on {instance_type} ({memory_gib} GiB of memory) over a {size_gib} \
                 GiB root volume"
            );
            let before = held_instances(&router, &case).await;
            let (status, body) = launch(
                &router,
                &image_id,
                instance_type,
                &[
                    p("HibernationOptions.Configured", "true"),
                    p("BlockDeviceMapping.1.DeviceName", device.clone()),
                    p("BlockDeviceMapping.1.Ebs.VolumeSize", size_gib.to_string()),
                    p("BlockDeviceMapping.1.Ebs.Encrypted", "true"),
                ],
            )
            .await;
            if size_gib > memory_gib {
                assert_eq!(
                    status, 200,
                    "case {case:?}: a volume above the memory must be served, got {status} with \
                     body {body}"
                );
                continue;
            }
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "UnsupportedHibernationConfiguration"),
                "case {case:?}: a volume that could not hold the memory must be refused, got \
                 {status} with body {body}"
            );
            assert_eq!(
                error_message(&body),
                ROOT_VOLUME_TOO_SMALL_MESSAGE,
                "case {case:?}: expected AWS's fixed sentence for the class, got body {body}"
            );
            assert_eq!(
                held_instances(&router, &case).await,
                before,
                "case {case:?}: a refused launch must create no instance"
            );
        }
    }
}
