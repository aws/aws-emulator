// SPDX-License-Identifier: CC0-1.0

//! The PURCHASE OPTION a launch names, and the implicit Spot Instance request a `spot` launch
//! is fulfilled by.
//!
//! "Describes the market (purchasing) option for the instances"
//! (`RunInstancesRequest$InstanceMarketOptions`): a launch that names the `spot` market is not
//! an on-demand launch at all — Amazon EC2 places it as a Spot Instance, and the request it was
//! placed by is a Spot Instance request OF THE ACCOUNT, describable by
//! `DescribeSpotInstanceRequests` and cancellable by `CancelSpotInstanceRequests` exactly like
//! one a caller placed through `RequestSpotInstances`. The instance it launched names that
//! request (`Instance$SpotInstanceRequestId`) and reports the `spot` member of
//! `InstanceLifecycleType`, which is how a client tells a Spot Instance from an on-demand one.
//!
//! So the request is MINTED here rather than implied: one record per instance the launch mints,
//! already `active` / `fulfilled` because the instance it asked for exists by the time the
//! launch answers, written through the store's one writer of a Spot Instance request
//! ([`ComAmazonawsEc2Amazonec2State::insert_spot_instance_request`]) so a request a launch
//! placed and one a caller placed are the same record, charged for the same way and moved by
//! the same clock.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every other
//! primitive there.

use super::*;

/// The `MarketType` enum's `spot` member: the purchase option that makes a launch a Spot
/// launch.
pub const MARKET_TYPE_SPOT: &str = "spot";

/// The `InstanceInterruptionBehavior` enum's `hibernate` member, which a launch enabled for
/// hibernation is placed with: "if `Configured` … is set to `true`, the
/// `InstanceInterruptionBehavior` parameter is automatically set to `hibernate`"
/// (`SpotMarketOptions$InstanceInterruptionBehavior`).
pub const INSTANCE_INTERRUPTION_BEHAVIOR_HIBERNATE: &str = "hibernate";

/// The purchase option one stored instance runs under, as `Instance$InstanceLifecycle` reports
/// it — [`INSTANCE_LIFECYCLE_SPOT`] for an instance a Spot Instance request launched, and
/// `None` for an on-demand one, which carries no lifecycle word at all.
///
/// The ONE reading of an instance's lifecycle, so the instance report, the `instance-lifecycle`
/// filter and what the guest's own metadata service publishes cannot disagree about one
/// instance. An instance is a Spot Instance exactly when it names the request it was launched
/// to fulfill, whether that request was placed by `RequestSpotInstances`, by a fleet, or
/// implicitly by a `spot` launch ([`SpotLaunchPurchase`]).
#[must_use]
pub fn instance_lifecycle_of(instance: &InstanceRecord) -> Option<&'static str> {
    instance
        .spot_instance_request_id
        .as_ref()
        .map(|_| INSTANCE_LIFECYCLE_SPOT)
}

/// What a launch's `InstanceMarketOptions` asks for, once read: the Spot request one instance
/// of the launch is fulfilled by.
///
/// Read ONCE per launch ([`spot_launch_purchase`]) and spent once per instance the launch
/// mints, so every instance of one `RunInstances` call is placed on the same terms.
#[derive(Debug, Clone)]
pub struct SpotLaunchPurchase {
    /// "The Spot Instance request type" (`SpotMarketOptions$SpotInstanceType`), defaulted to
    /// [`SPOT_INSTANCE_TYPE_ONE_TIME`] for a launch that named none.
    pub request_type: String,
    /// "The behavior when a Spot Instance is interrupted"
    /// (`SpotMarketOptions$InstanceInterruptionBehavior`): `hibernate` for a launch enabled for
    /// hibernation, which "is automatically set to `hibernate`", `terminate` otherwise, and the
    /// behaviour the launch named where it named one.
    pub interruption_behavior: String,
    /// "The maximum hourly price that you're willing to pay for a Spot Instance"
    /// (`SpotMarketOptions$MaxPrice`), or `None` for a launch that named none — which "will pay
    /// the current Spot price" and so reports no maximum of its own.
    ///
    /// Recorded as the request's own maximum, and not weighed against the Spot price in force
    /// here: a maximum is weighed where a FULFILMENT IS STILL OWED — a request
    /// `RequestSpotInstances` left `open`, which the clock then either fulfills or leaves
    /// `price-too-low` — and the request a launch places has none owed, the launch itself having
    /// placed the instance. What AWS answers a `spot` launch whose maximum is below the price in
    /// force is not recorded for this operation, so no refusal is invented for it.
    pub max_price: Option<String>,
    /// "The end date of the request" (`SpotMarketOptions$ValidUntil`), where the launch named
    /// one.
    pub valid_until: Option<::aws_smithy_types::DateTime>,
}

/// The purchase option the launch's `InstanceMarketOptions` names, as the Spot request it asks
/// for — or `None` when the launch is an ordinary on-demand launch.
///
/// A launch is a SPOT launch when its market type is [`MARKET_TYPE_SPOT`]; one that names no
/// market options, or any other member of the `MarketType` catalog, mints no Spot Instance
/// request. `hibernating` is whether the launch enabled the instance for hibernation, which
/// decides the interruption behaviour a launch that named none gets: "if `Configured` … is set
/// to `true`, the `InstanceInterruptionBehavior` parameter is automatically set to `hibernate`
/// … if `Configured` … is set to `false` or `null`, the `InstanceInterruptionBehavior`
/// parameter is automatically set to `terminate`"
/// (`SpotMarketOptions$InstanceInterruptionBehavior`).
#[must_use]
pub fn spot_launch_purchase(
    options: Option<&crate::ops::types::InstanceMarketOptionsRequest>,
    hibernating: bool,
) -> Option<SpotLaunchPurchase> {
    let options = options?;
    if options.market_type.as_deref() != Some(MARKET_TYPE_SPOT) {
        return None;
    }
    let spot = options.spot_options.clone().unwrap_or_default();
    let default_behavior = if hibernating {
        INSTANCE_INTERRUPTION_BEHAVIOR_HIBERNATE
    } else {
        INSTANCE_INTERRUPTION_BEHAVIOR_TERMINATE
    };
    Some(SpotLaunchPurchase {
        request_type: spot
            .spot_instance_type
            .filter(|request_type| !request_type.is_empty())
            .unwrap_or_else(|| SPOT_INSTANCE_TYPE_ONE_TIME.to_string()),
        interruption_behavior: spot
            .instance_interruption_behavior
            .filter(|behavior| !behavior.is_empty())
            .unwrap_or_else(|| default_behavior.to_string()),
        max_price: spot.max_price.filter(|price| !price.is_empty()),
        valid_until: spot.valid_until,
    })
}

/// Everything one FULFILLED Spot Instance request is minted from: the instance it launched and
/// the terms it was placed on.
#[derive(Debug)]
pub struct FulfilledSpotRequest<'a> {
    /// The instance the launch minted for this request, which the request names
    /// (`SpotInstanceRequest$InstanceId`).
    pub instance_id: &'a str,
    /// "The Availability Zone in which the request is launched"
    /// (`SpotInstanceRequest$LaunchedAvailabilityZone`): the zone that instance was placed in.
    pub availability_zone: &'a str,
    /// The Region the request belongs to, which the record carries like every other Spot
    /// Instance request's.
    pub region: &'a str,
    /// When the launch placed it, which is both the request's `CreateTime` and the instant its
    /// `fulfilled` status was reached — the launch fulfilled it.
    pub at: SystemTime,
    /// The terms the launch's `InstanceMarketOptions` asked for.
    pub purchase: &'a SpotLaunchPurchase,
    /// "Additional information for launching instances"
    /// (`SpotInstanceRequest$LaunchSpecification`): the launch this request placed, as the
    /// modelled specification reports it.
    pub launch: LaunchSpecification,
    /// "The product description associated with the Spot Instance"
    /// (`SpotInstanceRequest$ProductDescription`), read off the AMI the launch used
    /// ([`ComAmazonawsEc2Amazonec2State::spot_product_description`]).
    pub product_description: &'a str,
}

impl ComAmazonawsEc2Amazonec2State {
    /// Mint the Spot Instance request that a `spot` launch's instance was launched to fulfill,
    /// and answer its id.
    ///
    /// The record is `active` / `fulfilled` from the moment it exists, naming the instance and
    /// the zone it was placed in: the launch itself did the fulfilling, so there is no
    /// evaluation left for the clock to make and no fulfillment owed
    /// ([`SpotInstanceRequestRecord::fulfillment`] is `None`). Everything else about it is a
    /// Spot Instance request like any other — it is stored by the one writer of one, counts
    /// against the same ceilings and is cancelled by the same cancellation, which reports
    /// [`SPOT_STATUS_REQUEST_CANCELED_AND_INSTANCE_RUNNING`] while the instance it launched
    /// keeps running.
    pub fn insert_fulfilled_spot_instance_request(
        &mut self,
        spec: FulfilledSpotRequest<'_>,
    ) -> String {
        // "For a persistent request, the request remains active until the `ValidUntil` date and
        // time is reached. Otherwise, the request remains active until you cancel it"
        // (`SpotMarketOptions$ValidUntil`): the end date is reported only where the launch named
        // one, and the instant the record holds is where an `open` request would stop being
        // valid — which this one, already `active`, never reaches.
        let valid_until = spec
            .purchase
            .valid_until
            .map(date_time_to_system_time)
            .unwrap_or_else(|| due_system_time(spec.at, DEFAULT_SPOT_REQUEST_VALIDITY));
        let view = SpotInstanceRequest {
            // Minted by the store's one writer below.
            spot_instance_request_id: None,
            state: Some(SPOT_REQUEST_STATE_ACTIVE.to_string()),
            status: Some(SpotInstanceStatus {
                code: Some(SPOT_STATUS_FULFILLED.to_string()),
                message: Some(SPOT_STATUS_MESSAGE_FULFILLED.to_string()),
                update_time: Some(system_time_to_date_time(spec.at)),
            }),
            create_time: Some(system_time_to_date_time(spec.at)),
            r#type: Some(spec.purchase.request_type.clone()),
            instance_interruption_behavior: Some(spec.purchase.interruption_behavior.clone()),
            // The request became active the instant the launch placed it, which `CreateTime`
            // already reports, so it carries no start date of its own.
            valid_from: None,
            valid_until: spec.purchase.valid_until,
            // Neither member belongs to a launch's implicit request: a launch group and an
            // Availability Zone group are `RequestSpotInstances` parameters, which an
            // `InstanceMarketOptions` has no counterpart of.
            launch_group: None,
            availability_zone_group: None,
            spot_price: spec.purchase.max_price.clone(),
            product_description: Some(spec.product_description.to_string()),
            launch_specification: Some(spec.launch),
            // The tags a launch asks for reach the resources the launch CREATES, which a Spot
            // Instance request is not one of (`RunInstancesRequest$TagSpecifications` names
            // the instances and the volumes), so the request carries none.
            tags: Some(Vec::new()),
            instance_id: Some(spec.instance_id.to_string()),
            launched_availability_zone: Some(spec.availability_zone.to_string()),
            // "Either `launchedAvailabilityZone` or `launchedAvailabilityZoneId` can be
            // specified, but not both" (`SpotInstanceRequest$LaunchedAvailabilityZone`).
            launched_availability_zone_id: None,
            // "Deprecated" (`SpotInstanceRequest$BlockDurationMinutes` and
            // `ActualBlockHourlyPrice`): Spot blocks are not offered any more.
            block_duration_minutes: None,
            actual_block_hourly_price: None,
            // "The fault codes for the Spot Instance request, if any": a request the launch
            // fulfilled has none.
            fault: None,
        };
        self.insert_spot_instance_request(
            view,
            // Nothing is owed: the instance this request asked for was launched with it.
            None,
            due_instant(duration_until(valid_until)),
            spec.region,
            // The launch's own `ClientToken` names the LAUNCH it was spent on
            // ([`crate::state::launch_idempotency`]), not this request, so no Spot request
            // token claim is made for it.
            None,
            // The profile the launch named is associated with the instance by the launch
            // itself, so there is nothing left for a fulfillment to associate.
            None,
        )
    }
}
