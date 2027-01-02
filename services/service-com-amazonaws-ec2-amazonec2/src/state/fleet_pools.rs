// SPDX-License-Identifier: CC0-1.0

//! The pools an EC2 Fleet's LAUNCH TEMPLATE configurations describe, and how a target capacity
//! is allocated across them.
//!
//! "The launch template and overrides" (`CreateFleetRequest$LaunchTemplateConfigs` and
//! `ModifyFleetRequest$LaunchTemplateConfigs`): the same list is read when a fleet is CREATED
//! and when its launch template configurations are MODIFIED, so the resolution lives here once
//! — a launch template the account does not hold, a version it does not have, an AMI it cannot
//! see, a subnet it has none of or a zone the signed Region does not have are refused the one
//! way, and the launch a pool places is built the one way.
//!
//! The allocation of a capacity across those pools lives here for the same reason: a fleet that
//! was created at a capacity and one that was scaled up to it place their instances in the same
//! pools, because both read [`plan_fleet_placements`].
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every other
//! primitive there.

use super::*;

use crate::ops::types::{
    FleetLaunchTemplateConfig, FleetLaunchTemplateConfigRequest, FleetLaunchTemplateOverrides,
    FleetLaunchTemplateOverridesRequest, FleetLaunchTemplateSpecification,
    LaunchTemplateAndOverridesResponse, OnDemandOptions, PlacementResponse, SpotOptions,
};

/// One pool of an EC2 Fleet as a launch template configuration RESOLVED it: the launch its
/// instances are placed from, what one of them provides, how it is ordered against the other
/// pools, and what the fleet reports about it.
///
/// A pool is one (launch template, override) pair — "any parameters that you specify override
/// the same parameters in the launch template"
/// (`FleetLaunchTemplateConfigRequest$Overrides`) — and a configuration with no overrides is
/// ONE pool: the template version as it stands. The CAPACITY TYPE is not part of a pool: one
/// resolved pool places a fleet's Spot capacity and its On-Demand capacity alike, which is why
/// the lifecycle is decided where the capacity is allocated ([`fleet_pool_placements`]).
#[derive(Debug, Clone)]
pub struct ResolvedFleetPool {
    /// The launch, as the modelled shape every placement of this crate takes.
    pub launch: LaunchSpecification,
    /// The tags the launch-template version this pool resolved to applies to the resources
    /// each of its launches creates ([`LaunchTags`]).
    pub launch_tags: LaunchTags,
    /// "The number of units provided by the specified instance type"
    /// (`FleetLaunchTemplateOverridesRequest$WeightedCapacity`).
    pub weighted_capacity: f64,
    /// "The priority for the launch template override. The highest priority is launched
    /// first" (`$Priority`), with [`LOWEST_FLEET_OVERRIDE_PRIORITY`] for a pool that names
    /// none.
    pub priority: f64,
    /// "The maximum price per unit hour that you are willing to pay for a Spot Instance"
    /// (`$MaxPrice`).
    pub max_price: Option<String>,
    /// Why NO instance of this pool can be launched, when the launch it describes is one this
    /// account cannot make at all: the error code and the sentence EC2 reports for it.
    ///
    /// A fleet is a request for capacity across several pools, so a pool that cannot launch is
    /// not a refusal of the whole request: "information about the instances that could not be
    /// launched by the fleet" (`CreateFleetResult$Errors`) is what EC2 answers for it, beside
    /// the instances the other pools did launch. The pool therefore places nothing
    /// ([`plan_fleet_placements`]) and is reported as an error
    /// ([`ComAmazonawsEc2Amazonec2State::fleet_launch_errors`]).
    pub unlaunchable: Option<(String, String)>,
    /// What the fleet reports about the pool.
    pub view: LaunchTemplateAndOverridesResponse,
}

/// What a request's `LaunchTemplateConfigs` resolved to.
#[derive(Debug, Clone)]
pub struct ResolvedFleetConfigs {
    /// One pool per (launch template, override) pair, in the order the request gave them.
    pub pools: Vec<ResolvedFleetPool>,
    /// The configurations as the fleet stores and reports them
    /// (`FleetData$LaunchTemplateConfigs`), with the launch template id and version resolved.
    pub configs: Vec<FleetLaunchTemplateConfig>,
    /// Whether any configuration named NO launch template version: "the launch template
    /// version number, `$Latest`, or `$Default`. You must specify a value, otherwise the
    /// request fails" (`FleetLaunchTemplateSpecificationRequest$Version`).
    ///
    /// The requirement is reported rather than refused here, so the CALLER refuses it at the
    /// point its own sequence puts it — after it has answered the `DryRun` the request may
    /// carry and before its first write ([`fleet_version_missing`] is the one refusal they
    /// answer with).
    pub names_no_version: bool,
}

/// Refuse a fleet configuration that names no launch template version: HTTP 400
/// `MissingParameter`, naming the member the specification left out.
///
/// The ONE refusal both fleet surfaces answer for it, so the requirement is worded once
/// however the configuration reached the service.
pub fn fleet_version_missing<E>() -> Scaffolded<E> {
    Scaffolded::missing_parameter(FLEET_VERSION_MISSING_MESSAGE)
}

/// The sentence both fleet surfaces answer a configuration that names no launch template
/// version with: fixed text end to end, naming the member the specification left out and
/// nothing of the request.
pub const FLEET_VERSION_MISSING_MESSAGE: &str = "Version in LaunchTemplateSpecification is missing.";

/// The parameter EC2 names the AMI ids a fleet would launch from by, in the refusal of a
/// configuration that names none.
///
/// A fleet's AMIs come from several request members at once — each override's own `ImageId` and,
/// where an override states none, the launch template version's
/// (`FleetLaunchTemplateOverridesRequest$ImageId`, `RequestLaunchTemplateData$ImageId`) — so the
/// parameter AWS states is the LIST its validator assembles out of them rather than a member this
/// model declares, spelled as the recorded refusal spells it.
pub const FLEET_AMI_ID_LIST_PARAMETER: &str = "amiIdList";

/// Refuse a fleet whose configuration names no AMI to launch from: HTTP 400
/// [`INVALID_PARAMETER_VALUE`] over the sentence EC2's parameter layer words for a parameter a
/// request left with no value at all ([`empty_parameter_message`]), naming the list of AMI ids
/// that came out empty.
///
/// One refusal for the one condition, however the configuration got there: an override that
/// names no AMI over a template version that names none either, and an `ImageId` stated with no
/// value at all — the empty string is no AMI id, so a pool carrying it has nothing to launch.
pub fn fleet_names_no_ami<E>() -> Scaffolded<E> {
    invalid_parameter_value(empty_parameter_message(FLEET_AMI_ID_LIST_PARAMETER))
}

/// The caller-chosen bytes one RESOLVED pool retains on the fleet record: the launch
/// specification it places every instance from, plus the price it pays.
///
/// Charged through the one definition of a launch specification's charge
/// ([`spot_instance_request_payload_bytes`]), which is what a Spot Instance request placed from
/// the same pool is charged, so the two cannot read one launch's bytes differently.
pub fn resolved_fleet_pool_bytes(pool: &ResolvedFleetPool) -> usize {
    let probe = crate::ops::types::SpotInstanceRequest {
        launch_specification: Some(pool.launch.clone()),
        spot_price: pool.max_price.clone(),
        ..crate::ops::types::SpotInstanceRequest::default()
    };
    spot_instance_request_payload_bytes(&probe, None)
        // The launch source's tags are retained by every resource one of this pool's launches
        // creates, and a second time by the Spot Instance request a Spot pool places it
        // through, so both copies are charged here — through the one definition of that charge
        // ([`LaunchTags::payload_bytes`]), the same one the creates ask for before they write.
        .saturating_add(pool.launch_tags.payload_bytes().saturating_mul(2))
}

/// How many pools a `FleetLaunchTemplateConfigRequest` list DESCRIBES: one per override, and
/// one for a configuration that names no override at all — the template as it stands.
///
/// Counted before anything is resolved, because that count is the per-pool work one call asks
/// for (a launch template, a version, an AMI, a subnet and a zone lookup each), which
/// [`MAX_FLEET_POOLS`] bounds.
pub fn fleet_template_pool_count(configs: &[FleetLaunchTemplateConfigRequest]) -> usize {
    configs
        .iter()
        .map(|config| config.overrides.as_ref().map_or(1, Vec::len).max(1))
        .fold(0usize, usize::saturating_add)
}

/// Resolve every pool the `configs` describe, refusing the whole request for any resource the
/// account cannot resolve.
///
/// A launch that names a launch template the account does not hold, a version it does not
/// have, an AMI it cannot see, a subnet it has none of or a zone the signed Region does not
/// have describes a launch that could never happen, so it is refused with that resource's own
/// error code — the answer `RunInstances` gives for the same launch. Nothing is written here:
/// this runs after a fleet's `DryRun` has been answered and before its first write. `operation`
/// is the operation named by the refusal of an override member this service resolves no pool
/// from.
pub fn fleet_template_pools<E>(
    store: &ComAmazonawsEc2Amazonec2State,
    region: &str,
    zones: &[AvailabilityZoneRecord],
    configs: &[FleetLaunchTemplateConfigRequest],
    operation: &str,
) -> Result<ResolvedFleetConfigs, Scaffolded<E>> {
    let mut pools: Vec<ResolvedFleetPool> = Vec::new();
    let mut stored: Vec<FleetLaunchTemplateConfig> = Vec::with_capacity(configs.len());
    let mut names_no_version = false;
    for config in configs {
        // "The launch template to use. You must specify either the launch template ID or
        // launch template name in the request"
        // (`FleetLaunchTemplateConfigRequest$LaunchTemplateSpecification`): a configuration
        // with no template names no launch at all.
        let Some(specification) = config.launch_template_specification.as_ref() else {
            return Err(Scaffolded::missing_parameter(
                "Each launchTemplateConfig must contain the parameter \
                 launchTemplateSpecification",
            ));
        };
        let template_id = match (
            specification.launch_template_id.as_deref(),
            specification.launch_template_name.as_deref(),
        ) {
            // "You must specify either the launch template ID or launch template name in the
            // request" (`$LaunchTemplateSpecification`), so naming both is refused as a
            // parameter combination and naming neither as a missing parameter.
            (Some(_), Some(_)) => {
                return Err(Scaffolded::invalid_parameter_combination(
                    "Either the launch template ID or the launch template name may be \
                     specified for a launchTemplateConfig, but not both",
                ));
            }
            (None, None) => {
                return Err(Scaffolded::missing_parameter(
                    "Each launchTemplateSpecification must contain either the parameter \
                     LaunchTemplateId or the parameter LaunchTemplateName",
                ));
            }
            // A launch template id is one the SERVICE minted, so an id this account holds no
            // template under is not a launch template id at all — the refusal this operation
            // answers for one, recorded by `ec2.create-fleet-contract`, and the same verdict
            // the describes of the account's launch templates give an unminted id.
            (Some(id), None) => {
                if !launch_template_id_is_well_formed(id) || !store.launch_templates.contains_key(id)
                {
                    return Err(specified_launch_template_id_is_malformed(id));
                }
                id.to_string()
            }
            // A NAME has no shape to be wrong — the modelled `LaunchTemplateName` of this
            // specification publishes the bounds and the character set a name is held to
            // (`smithy_query(query="shape",shape="FleetLaunchTemplateSpecificationRequest")`),
            // and a value outside them is refused as no name at all before this resolution is
            // reached ([`invalid_launch_template_name_malformed`]) — so a readable name this
            // account holds no template under is a LOOKUP failure, and this surface's member
            // names exactly ONE template, which is the template the refusal names
            // ([`specified_launch_template_name_not_found`]).
            (None, Some(name)) => store
                .launch_template_id_for_name(name)
                .ok_or_else(|| specified_launch_template_name_not_found(name))?,
        };
        let Some(record) = store.launch_templates.get(&template_id) else {
            return Err(specified_launch_template_id_is_malformed(&template_id));
        };
        // "The launch template version number, `$Latest`, or `$Default`. YOU MUST SPECIFY A
        // VALUE, OTHERWISE THE REQUEST FAILS"
        // (`FleetLaunchTemplateSpecificationRequest$Version`): unlike the launch's own
        // `LaunchTemplateSpecification`, which documents "Default: The default version of the
        // launch template", this shape names no default — a fleet places from ONE version of
        // the template for as long as it stands, so which version that is is the request's to
        // state. A configuration that leaves it out is REFUSED, by the caller of this
        // resolution ([`ResolvedFleetConfigs::names_no_version`]) rather than here: the
        // recorded contract of this surface answers `DryRunOperation` for a dry run of a
        // request whose configuration names no version, so the requirement is read on the real
        // call alone. The pools are still resolved here, against the version a launch with none
        // named would take, so a request that is refused for ANOTHER resource it names is
        // refused for that reason first.
        let named_version = specification
            .version
            .as_deref()
            .filter(|version| !version.is_empty());
        if named_version.is_none() {
            names_no_version = true;
        }
        let version = named_version.unwrap_or(LAUNCH_TEMPLATE_VERSION_DEFAULT);
        let number = resolve_launch_template_version(record, version)?;
        let Some(data) = record.versions.get(&number).map(|held| held.data.clone()) else {
            return Err(Scaffolded::internal_error(format!(
                "launch template '{template_id}' version '{version}' could not be read back"
            )));
        };
        // The template as the fleet reports it: the id and the version the request RESOLVED
        // to, so a report names the version the instances were launched from rather than the
        // alias that selected it.
        let template_view = FleetLaunchTemplateSpecification {
            launch_template_id: Some(template_id.clone()),
            launch_template_name: specification.launch_template_name.clone(),
            version: Some(number.to_string()),
        };

        let overrides: Vec<Option<&FleetLaunchTemplateOverridesRequest>> =
            match config.overrides.as_deref() {
                None | Some([]) => vec![None],
                Some(entries) => entries.iter().map(Some).collect(),
            };
        let mut stored_overrides: Vec<FleetLaunchTemplateOverrides> = Vec::new();
        for over in overrides {
            if let Some(over) = over {
                // "If you specify `InstanceRequirements`, you can't specify `InstanceType`"
                // (`FleetLaunchTemplateOverridesRequest$InstanceRequirements`): an override
                // carrying both says which instance type its pool launches twice. Asked
                // FIRST, through the one place that rule lives, so a request that names both
                // is told about the combination rather than about the member below.
                if over.instance_type.is_some() && over.instance_requirements.is_some() {
                    return Err(create_fleet_requirements_with_instance_type());
                }
                // The override members this launch path does not apply to the instance it
                // launches. Refused rather than accepted and dropped: an instance that does
                // not carry the profile, the metadata options or the volumes the caller
                // asked for is not the instance the request described.
                for (member, named) in [
                    (
                        "instanceRequirements",
                        over.instance_requirements.is_some(),
                    ),
                    ("blockDeviceMappings", over.block_device_mappings.is_some()),
                    ("iamInstanceProfile", over.iam_instance_profile.is_some()),
                    ("metadataOptions", over.metadata_options.is_some()),
                ] {
                    if named {
                        return Err(unsupported_operation(format!(
                            "{operation} launches the instances a launch template and the \
                             instance type, subnet, Availability Zone, key pair and AMI of \
                             an override describe; the override member '{member}' is not \
                             one this service applies"
                        )));
                    }
                }
            }

            // "Either `AvailabilityZone` or `AvailabilityZoneId` must be specified in the
            // request, but not both" (`$AvailabilityZone`), and the zone has to be one the
            // signed Region has.
            // An optional member carrying the EMPTY STRING names no value, so an override that
            // left either member empty names no zone at all — the pair rule below does not
            // fire for it, and nothing is resolved for it.
            let zone = match (
                over.and_then(|over| over.availability_zone.as_deref())
                    .filter(|zone_name| !zone_name.is_empty()),
                over.and_then(|over| over.availability_zone_id.as_deref())
                    .filter(|zone_id| !zone_id.is_empty()),
            ) {
                (Some(_), Some(_)) => {
                    return Err(Scaffolded::invalid_parameter_combination(
                        "Either availabilityZone or availabilityZoneId may be specified for \
                         a launch template override, not both",
                    ));
                }
                (Some(zone_name), None) => Some(availability_zone_of_region(
                    zones,
                    region,
                    "availabilityZone",
                    zone_name,
                    |zone| zone.zone_name.as_str(),
                )?),
                (None, Some(zone_id)) => Some(availability_zone_of_region(
                    zones,
                    region,
                    "availabilityZoneId",
                    zone_id,
                    |zone| zone.zone_id.as_str(),
                )?),
                (None, None) => None,
            };
            if let Some(subnet_id) = over.and_then(|over| over.subnet_id.as_deref()) {
                if !store.subnets.contains_key(subnet_id) {
                    return Err(invalid_subnet_id_not_found(subnet_id));
                }
            }
            let max_price = over.and_then(|over| over.max_price.clone());
            validate_hourly_price("maxPrice", max_price.as_deref())?;

            // "The ID of the AMI" (`$ImageId`) an override names, falling back to the
            // template version's own: a pool with no AMI has nothing to launch, and neither has
            // one whose AMI is stated with no value at all — the empty string is no AMI id. EC2
            // refuses either for the list of AMI ids that came out empty
            // ([`fleet_names_no_ami`]).
            let image_id = over
                .and_then(|over| over.image_id.clone())
                .or_else(|| data.image_id.clone())
                .filter(|image_id| !image_id.is_empty());
            let Some(image_id) = image_id else {
                return Err(fleet_names_no_ami());
            };
            // "Alternatively, you can specify a Systems Manager parameter … The Systems Manager
            // parameter will resolve to an AMI ID on launch"
            // (`RequestLaunchTemplateData$ImageId`): a pool whose AMI is named by a
            // `resolve:ssm:` reference launches from the AMI that reference names, so the
            // reference is RESOLVED here rather than looked up as an AMI id — which no
            // reference is — through the one reading of such a reference this crate has
            // ([`resolved_image_alias_id`]). The pools are resolved under this store's lock, so
            // no other service is asked from here and the reference is read against the
            // published parameter catalog this service itself projects
            // ([`AliasResolution::Unknown`], which is the answer every reader gets when no
            // Parameter Store was asked); a reference nothing publishes is refused in the words
            // every reader of an unresolvable reference is refused with.
            let image_id = match ssm_image_alias_parameter(&image_id) {
                Some(reference) => {
                    resolved_image_alias_id(store, reference, AliasResolution::Unknown)?
                }
                None => image_id,
            };
            require_visible_image(store, region, &image_id)?;

            // "If this value is not specified, the default is 1" (`$WeightedCapacity`). A
            // weight of zero or less would make a pool provide nothing however many
            // instances it launched, so it is refused rather than letting a fleet ask for an
            // unbounded number of instances.
            let weighted_capacity = over
                .and_then(|over| over.weighted_capacity)
                .unwrap_or(DEFAULT_FLEET_INSTANCE_WEIGHT);
            if !weighted_capacity.is_finite() || weighted_capacity <= 0.0 {
                return Err(Scaffolded::invalid_parameter_value(format!(
                    "Invalid value '{weighted_capacity}' for weightedCapacity. \
                     It must be the number of units one instance provides"
                )));
            }
            // "Valid values are whole numbers starting at `0`. The lower the number, the
            // higher the priority. If no number is set, the launch template override has the
            // lowest priority" (`$Priority`).
            let priority = match over.and_then(|over| over.priority) {
                None => LOWEST_FLEET_OVERRIDE_PRIORITY,
                Some(priority) if priority.is_finite() && priority >= 0.0 => priority,
                Some(priority) => {
                    return Err(Scaffolded::invalid_parameter_value(format!(
                        "Invalid value '{priority}' for priority. \
                         Valid values are whole numbers starting at 0"
                    )));
                }
            };

            let override_view = FleetLaunchTemplateOverrides {
                instance_type: over.and_then(|over| over.instance_type.clone()),
                max_price: max_price.clone(),
                subnet_id: over.and_then(|over| over.subnet_id.clone()),
                // The zone the request named, as the Region's own name and id for it, so a
                // report names one zone the same way however the request spelled it.
                availability_zone: zone.map(|zone| zone.zone_name.clone()),
                availability_zone_id: zone.map(|zone| zone.zone_id.clone()),
                weighted_capacity: Some(weighted_capacity),
                priority: over.and_then(|over| over.priority),
                placement: over
                    .and_then(|over| over.placement.as_ref())
                    .map(|placement| PlacementResponse {
                        group_name: placement.group_name.clone(),
                    }),
                // Both are refused above, so no pool carries either.
                instance_requirements: None,
                block_device_mappings: None,
                image_id: over.and_then(|over| over.image_id.clone()),
            };
            let launch = launch_from_template_data(
                &data,
                &LaunchOverrides {
                    instance_type: over.and_then(|over| over.instance_type.as_deref()),
                    subnet_id: over.and_then(|over| over.subnet_id.as_deref()),
                    availability_zone: zone.map(|zone| zone.zone_name.as_str()),
                    key_name: over.and_then(|over| over.key_name.as_deref()),
                    image_id: Some(&image_id),
                },
            );
            // "The tags to apply to the resources that are created during instance launch"
            // (`RequestLaunchTemplateData$TagSpecifications`): every launch this pool places is
            // a launch from this version, so it applies the version's tags to the instance, the
            // volume and the interfaces it creates — held to the bounds a resource's tags are
            // held to before anything retains a copy of them.
            let launch_tags = LaunchTags::of_launch_template(&data);
            launch_tags.validate()?;
            // ...and the two system tags Amazon EC2 puts on an instance launched FROM a launch
            // template, naming this template and the version NUMBER this pool resolved —
            // never the `$Latest` or `$Default` alias that selected it, since the instance ran
            // one version — through the one writer of that pair
            // ([`crate::state::apply_launch_template_system_tags`]), which a caller's own
            // `RunInstances` from the same version leaves behind as well. Stamped AFTER the
            // bound above: they are the SERVICE's own rather than part of what the caller asked
            // a resource to carry.
            let launch_tags = launch_tags.with_launch_template_system_tags(&template_id, number);
            // The type this pool's instances are PLACED as has to be one the catalog holds.
            // An override names it on the request, where the model's own value set holds it to
            // the catalog, but a type the pool took from the template VERSION reached here
            // without passing it: a template stores launch PARAMETERS, so such a type is a
            // finding on the write that stored it and a refusal on every placement that tries
            // to use it — through the one writer of that refusal, which the launch and the
            // Spot Fleet pools answer from as well, so no fleet reports an instance of a type
            // that does not exist.
            if let Some(refusal) = unplaceable_instance_type(launch.instance_type.as_deref()) {
                return Err(refusal);
            }
            // "Specify an instance type and an AMI that have matching architectures": an AMI
            // built for another processor architecture cannot boot on this pool's instance type,
            // so NO instance of this pool can be launched — which a fleet reports per pool
            // rather than refusing the whole request, because the fleet's other pools can still
            // place its capacity. The reason is read through the one place this crate weighs an
            // AMI's architecture against an instance type
            // ([`ComAmazonawsEc2Amazonec2State::launch_architecture_mismatch`]), so a fleet and
            // a launch naming the same pair answer the same sentence.
            let unlaunchable = launch
                .instance_type
                .as_deref()
                .and_then(|instance_type| {
                    store.launch_architecture_mismatch(&image_id, instance_type)
                })
                .map(|message| (INVALID_PARAMETER_VALUE.to_string(), message));
            // A configuration that gave no overrides reports none: the pool IS the template
            // version, so there is nothing an override replaced in it.
            let reported_override = over.is_some().then(|| override_view.clone());
            if let Some(reported) = reported_override.clone() {
                stored_overrides.push(reported);
            }
            pools.push(ResolvedFleetPool {
                launch,
                launch_tags,
                weighted_capacity,
                priority,
                max_price,
                unlaunchable,
                view: LaunchTemplateAndOverridesResponse {
                    launch_template_specification: Some(template_view.clone()),
                    overrides: reported_override,
                },
            });
        }
        stored.push(FleetLaunchTemplateConfig {
            launch_template_specification: Some(template_view),
            overrides: (!stored_overrides.is_empty()).then_some(stored_overrides),
        });
    }
    Ok(ResolvedFleetConfigs {
        pools,
        configs: stored,
        names_no_version,
    })
}

/// The pools `capacity` units of ONE capacity type are placed in, with the number of instances
/// each places.
///
/// `pools` are the resolved pools in the order the capacity type's allocation strategy puts
/// them in, and `spread` says whether the capacity is spread across all of them or drawn from
/// the first; the arithmetic is the one allocation of a target capacity across weighted pools
/// this crate has ([`fleet_placement_counts`]). `room` is what this store can still place, so
/// a target capacity the model leaves unbounded cannot ask for more instances than there is
/// room for.
pub fn fleet_pool_placements(
    pools: &[&ResolvedFleetPool],
    lifecycle: &str,
    capacity: f64,
    spread: bool,
    room: usize,
) -> Vec<FleetPoolPlacement> {
    let weights: Vec<f64> = pools.iter().map(|pool| pool.weighted_capacity).collect();
    let counts = fleet_placement_counts(&weights, capacity, spread, room);
    pools
        .iter()
        .zip(counts)
        .map(|(pool, count)| FleetPoolPlacement {
            launch: pool.launch.clone(),
            launch_tags: pool.launch_tags.clone(),
            weighted_capacity: pool.weighted_capacity,
            priority: pool.priority,
            max_price: pool.max_price.clone(),
            view: FleetPoolView {
                launch_template_and_overrides: Some(pool.view.clone()),
                lifecycle: lifecycle.to_string(),
                weighted_capacity: pool.weighted_capacity,
                planned: count,
                unlaunchable: pool.unlaunchable.clone(),
            },
            count,
        })
        .collect()
}

/// What one allocation of an EC2 Fleet's capacity is made of: the pools it may place in, the
/// options that decide how, the capacity of each type to place, the capacity the fleet already
/// holds, and the room this store has left.
///
/// Read by the create that places a fleet's first capacity and by the modification that scales
/// one up, so a fleet created at a capacity and a fleet scaled up to it place in the same pools.
#[derive(Debug, Clone)]
pub struct FleetCapacityPlan<'a> {
    /// The pools of the fleet's launch template configuration, in the order it described them.
    pub pools: &'a [ResolvedFleetPool],
    /// "The configuration of Spot Instances in an EC2 Fleet" (`FleetData$SpotOptions`), as the
    /// fleet is managed under it.
    pub spot_options: &'a SpotOptions,
    /// "The configuration of On-Demand Instances in an EC2 Fleet"
    /// (`FleetData$OnDemandOptions`).
    pub on_demand_options: &'a OnDemandOptions,
    /// The member of the fleet's own modelled Spot allocation-strategy catalog its options
    /// resolved to ([`fleet_allocation_strategy`]) — the word the allocation DECIDES by, never
    /// the token the fleet reads back.
    pub spot_allocation_strategy: &'static str,
    /// The same for the On-Demand allocation strategy.
    pub on_demand_allocation_strategy: &'static str,
    /// The On-Demand capacity units to place.
    pub on_demand_capacity: f64,
    /// The Spot capacity units to place.
    pub spot_capacity: f64,
    /// The On-Demand capacity the fleet already holds, which counts towards the minimum its
    /// options ask for.
    pub held_on_demand_capacity: f64,
    /// The Spot capacity the fleet already holds.
    pub held_spot_capacity: f64,
    /// How many instances this store can still place for the fleet.
    pub room: usize,
    /// How many of them may be Spot Instances, each of which takes a Spot Instance request of
    /// this store as well.
    pub spot_room: usize,
}

/// The pools one EC2 Fleet places `plan`'s capacity in, with the number of instances each
/// places — the ONE allocation of an EC2 Fleet's capacity.
///
/// "`prioritized` - EC2 Fleet uses the priority that you assigned to each launch template
/// override, launching the highest priority first", and the lower the number the higher the
/// priority (`OnDemandOptionsRequest$AllocationStrategy`,
/// `FleetLaunchTemplateOverridesRequest$Priority`); "indicates that the fleet uses a single
/// instance type to launch all Spot Instances" / "all Spot Instances into a single Availability
/// Zone" (`SpotOptionsRequest$SingleInstanceType` / `$SingleAvailabilityZone`) keeps the whole
/// Spot capacity in ONE pool, whatever the allocation strategy says, because every pool here is
/// one instance type in one zone; and "the number of Spot pools across which to allocate your
/// target Spot capacity … EC2 Fleet selects the cheapest Spot pools and evenly allocates your
/// target Spot capacity across the number of Spot pools that you specify"
/// (`$InstancePoolsToUseCount`) draws the capacity from that many pools and spreads it evenly
/// over them. This emulator holds no Spot price history, so the pools it draws from are the
/// FIRST that many the configuration gave — the order every other member of a launch template
/// configuration is read in.
///
/// "The minimum target capacity for Spot Instances in the fleet. If this minimum capacity isn't
/// reached, no instances are launched" (`SpotOptionsRequest$MinTargetCapacity`, and the same
/// sentence on the On-Demand options): what has to reach the minimum is the capacity the fleet
/// would then hold — what it holds already plus what these pools can ACTUALLY place — so a
/// fleet this store has no room for launches nothing at all rather than part of what was asked
/// for.
pub fn plan_fleet_placements(plan: &FleetCapacityPlan<'_>) -> Vec<FleetPoolPlacement> {
    // The On-Demand pools first, in the order the On-Demand allocation strategy puts them in.
    let prioritized =
        plan.on_demand_allocation_strategy == FLEET_ON_DEMAND_ALLOCATION_STRATEGY_PRIORITIZED;
    // A pool that can launch NOTHING takes no part in the allocation: its capacity would never
    // be placed, so allocating any of the target to it would leave the fleet short of capacity
    // the other pools could have provided. It is carried into the placement below with no
    // instances, because the fleet still REPORTS it ([`ResolvedFleetPool::unlaunchable`]).
    let launchable: Vec<&ResolvedFleetPool> = plan
        .pools
        .iter()
        .filter(|pool| pool.unlaunchable.is_none())
        .collect();
    let mut on_demand_pools: Vec<&ResolvedFleetPool> = launchable.clone();
    if prioritized {
        on_demand_pools.sort_by(|left, right| {
            left.priority
                .partial_cmp(&right.priority)
                .unwrap_or(::std::cmp::Ordering::Equal)
        });
    }
    let single_pool = plan.spot_options.single_instance_type == Some(true)
        || plan.spot_options.single_availability_zone == Some(true);
    let spot_pools_to_use = plan
        .spot_options
        .instance_pools_to_use_count
        .and_then(|count| usize::try_from(count).ok());
    let every_spot_pool: Vec<&ResolvedFleetPool> = launchable.clone();
    let drawn_from = if single_pool {
        1
    } else {
        spot_pools_to_use.unwrap_or(every_spot_pool.len())
    };
    let spot_pools: &[&ResolvedFleetPool] = every_spot_pool
        .get(..drawn_from.min(every_spot_pool.len()))
        .unwrap_or(&every_spot_pool);
    // The capacity is spread evenly across the pools it is drawn from whenever the
    // configuration asked for more than one of them — `diversified` draws from every pool, a
    // pool count from that many — and otherwise all of it is placed in the first.
    let spread_spot = !single_pool
        && (spot_pools_to_use.is_some()
            || plan.spot_allocation_strategy == SPOT_ALLOCATION_STRATEGY_DIVERSIFIED);

    let mut pools: Vec<FleetPoolPlacement> = Vec::new();
    // The On-Demand capacity is allocated first and the Spot capacity gets the room it leaves,
    // so the two together never place more instances than this store holds.
    let on_demand_placements = fleet_pool_placements(
        &on_demand_pools,
        INSTANCE_LIFECYCLE_ON_DEMAND,
        plan.on_demand_capacity,
        false,
        plan.room,
    );
    let planned_on_demand: usize = on_demand_placements
        .iter()
        .map(|pool| pool.count)
        .fold(0usize, usize::saturating_add);
    let spot_placements = fleet_pool_placements(
        spot_pools,
        INSTANCE_LIFECYCLE_SPOT,
        plan.spot_capacity,
        spread_spot,
        plan.spot_room.saturating_sub(planned_on_demand),
    );
    pools.extend(on_demand_placements);
    pools.extend(spot_placements);

    let planned_capacity = |lifecycle: &str| -> f64 {
        pools
            .iter()
            .filter(|pool| pool.view.lifecycle == lifecycle)
            .map(|pool| pool.weighted_capacity * pool.count as f64)
            .sum()
    };
    let below_minimum = [
        (
            plan.spot_options.min_target_capacity,
            INSTANCE_LIFECYCLE_SPOT,
            plan.held_spot_capacity,
        ),
        (
            plan.on_demand_options.min_target_capacity,
            INSTANCE_LIFECYCLE_ON_DEMAND,
            plan.held_on_demand_capacity,
        ),
    ]
    .into_iter()
    .any(|(minimum, lifecycle, held)| {
        minimum.is_some_and(|minimum| held + planned_capacity(lifecycle) < f64::from(minimum))
    });
    if below_minimum {
        for pool in &mut pools {
            pool.count = 0;
        }
    }
    // A pool that places nothing is not a pool the placement has: the instances name their
    // pool by index ([`FleetInstanceRecord::pool`]), so only the pools that place capacity are
    // answered — beside the pools that could launch NOTHING, which the fleet reports as the
    // launches it could not make ([`ComAmazonawsEc2Amazonec2State::fleet_launch_errors`]) and
    // which are therefore kept with no instances of their own.
    for pool in plan.pools.iter().filter(|pool| pool.unlaunchable.is_some()) {
        pools.push(FleetPoolPlacement {
            launch: pool.launch.clone(),
            launch_tags: pool.launch_tags.clone(),
            weighted_capacity: pool.weighted_capacity,
            priority: pool.priority,
            max_price: pool.max_price.clone(),
            view: FleetPoolView {
                launch_template_and_overrides: Some(pool.view.clone()),
                // The capacity type the fleet is placing, which is the lifecycle the launches
                // this pool could not make would have had.
                lifecycle: if plan.on_demand_capacity > 0.0 {
                    INSTANCE_LIFECYCLE_ON_DEMAND.to_string()
                } else {
                    INSTANCE_LIFECYCLE_SPOT.to_string()
                },
                weighted_capacity: pool.weighted_capacity,
                planned: 0,
                unlaunchable: pool.unlaunchable.clone(),
            },
            count: 0,
        });
    }
    pools.retain(|pool| pool.count > 0 || pool.view.unlaunchable.is_some());
    pools
}
