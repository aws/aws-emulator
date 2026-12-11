// SPDX-License-Identifier: CC0-1.0

//! The commercial software licenses Compute Optimizer has analysed FOR AN ACCOUNT.
//!
//! Compute Optimizer reports a license recommendation for an Amazon EC2 instance that RUNS a
//! commercial software license, and it reads that license through CloudWatch Application
//! Insights — the one `MetricSourceProvider` the model declares and the source "required to
//! generate recommendations for commercial software licenses"
//! (`LicenseConfiguration$metricsSource`). So the licenses this service can report are the
//! ones of the account's own live inventory and nothing else: an Amazon EC2 instance no
//! Application Insights application watches as a licensed workload has no license
//! recommendation at all, an instance Amazon EC2 does not hold in this endpoint's Region has
//! none either, and an account that runs no such instance reads the empty list.
//!
//! The same shape as the other inventory analyses of this service: the Amazon EC2 instance
//! analysis reads the Amazon EC2 inventory and the `AWS/EC2` series
//! ([`super::ec2_inventory`]), the Amazon EBS analysis the same inventory and the `AWS/EBS`
//! series ([`super::ebs_inventory`]), the Lambda analysis the AWS Lambda inventory
//! ([`super::lambda_inventory`]) and the database analysis the Amazon RDS inventory
//! ([`super::rds_inventory`]).
//!
//! [`analysed_licenses`] is the ONE selection every license surface of this service reads —
//! the recommendation reader, the summary that counts those rows and the export of the same
//! rows — so no two of them can disagree about which licenses the account holds. What is
//! DERIVED from one observation lives in [`super::licenses`].
//!
//! Reads only: the Amazon EC2 inventory and the Application Insights applications are other
//! services' state, and nothing here writes to either, nor to this service's own store. Each
//! store is read under its OWN lock, taken and released in turn, so no two of them are ever
//! held at once; and the rows one analysis KEEPS are bounded by [`MAX_ANALYSED_LICENSES`] and
//! the resources it reads of one component by [`MAX_WATCHED_RESOURCES_PER_COMPONENT`], so no
//! number of applications, components or instances another service's store holds can size the
//! rows a request builds or the allocation behind them.

use std::time::SystemTime;

use super::*;

use ::service_com_amazonaws_applicationinsights_ec2windowsbarleyservice as application_insights;
use ::service_com_amazonaws_ec2_amazonec2 as ec2;

/// How many licensed instances ONE analysis builds a row for, whatever the stores it reads
/// hold: the ceiling of the sweep itself, so the work behind a read is bounded by a number
/// THIS service states rather than by how many instances or applications a caller created.
///
/// Stated as a multiple of the largest page any reader of this service hands out
/// ([`MAX_PAGE_SIZE`]) rather than as a figure of its own, so the bound can never cut a page
/// short; past it the sweep stops rather than growing with the inventory. The same bound the
/// Amazon EC2 instance and Lambda sweeps of this service take
/// ([`MAX_ANALYSED_INSTANCES`], [`MAX_ANALYSED_FUNCTION_VERSIONS`]).
pub const MAX_ANALYSED_LICENSES: usize = 2 * MAX_PAGE_SIZE;

/// How many resources of one Application Insights component the sweep reads before it moves
/// on, for the same reason: a component's `ResourceList` is kept verbatim, so what this
/// service reads out of one per request is bounded here.
const MAX_WATCHED_RESOURCES_PER_COMPONENT: usize = 1_000;

/// The `Tier` values of a CloudWatch Application Insights component that name a SQL Server
/// workload, each with the LOWEST `LicenseEdition` whose licensed feature set covers what that
/// tier runs.
///
/// The tier is the metric source's own statement of the licensed software it monitors on the
/// grouped instances (`Tier`, from
/// `smithy_query(query="shape",shape="Tier",model_path="services/service-com-amazonaws-applicationinsights-ec2windowsbarleyservice/smithy-model/com-amazonaws-applicationinsights-ec2windowsbarleyservice.json")`),
/// so an instance one of these tiers names is an instance running the licensed product, and a
/// tier outside this table names no license this service analyses.
///
/// The edition beside it is the licensed product's own edition feature matrix: availability
/// groups are a feature of its ENTERPRISE edition, while a plain database server and a
/// failover cluster instance stay inside what the Standard edition licenses. That is the
/// observation `LicenseRecommendation` turns into a finding: a license sits above the edition
/// its workload was observed using exactly when the instance runs no feature of the higher
/// edition, which is when "your EC2 infrastructure isn't using any of the SQL server license
/// features you're paying for" (`LicenseRecommendation$finding`).
const SQL_SERVER_TIERS: &[(&str, &str)] = &[
    ("SQL_SERVER", LICENSE_EDITION_STANDARD),
    (
        "SQL_SERVER_FAILOVER_CLUSTER_INSTANCE",
        LICENSE_EDITION_STANDARD,
    ),
    (
        "SQL_SERVER_ALWAYSON_AVAILABILITY_GROUP",
        LICENSE_EDITION_ENTERPRISE,
    ),
];

/// The billing platforms whose instance-hour INCLUDES a SQL Server license, each with the
/// `LicenseEdition` that hour licenses.
///
/// AWS states the commercial software an instance's hour pays for on the AMI it was launched
/// from: "the platform details associated with the billing code of the AMI"
/// (`Image$PlatformDetails`) and the billing code itself (`Image$UsageOperation`). The pairs
/// are the SQL Server rows of Amazon's own billing-code table ("Understand AMI billing
/// information", the Amazon EC2 User Guide) — the same table this emulator's Amazon EC2
/// catalog takes `RunInstances:0002` for Windows from — so a license this service reports as
/// one AWS includes is one AWS really bills for.
///
/// `Web` is an edition of the licensed product that `LicenseEdition` does not name, so an
/// hour that includes it carries [`LICENSE_EDITION_NOT_FOUND`]: the license is included, and
/// its edition is not one the API can report.
const SQL_SERVER_BILLING_PLATFORMS: &[(&str, &str, &str)] = &[
    (
        "Windows with SQL Server Enterprise",
        "RunInstances:0102",
        LICENSE_EDITION_ENTERPRISE,
    ),
    (
        "Windows with SQL Server Standard",
        "RunInstances:0006",
        LICENSE_EDITION_STANDARD,
    ),
    (
        "Windows with SQL Server Web",
        "RunInstances:0202",
        LICENSE_EDITION_NOT_FOUND,
    ),
    (
        "Linux with SQL Server Enterprise",
        "RunInstances:0100",
        LICENSE_EDITION_ENTERPRISE,
    ),
    (
        "Linux with SQL Server Standard",
        "RunInstances:0004",
        LICENSE_EDITION_STANDARD,
    ),
    (
        "Linux with SQL Server Web",
        "RunInstances:0200",
        LICENSE_EDITION_NOT_FOUND,
    ),
    (
        "RHEL with SQL Server Enterprise",
        "RunInstances:0110",
        LICENSE_EDITION_ENTERPRISE,
    ),
    (
        "RHEL with SQL Server Standard",
        "RunInstances:0014",
        LICENSE_EDITION_STANDARD,
    ),
    (
        "RHEL with SQL Server Web",
        "RunInstances:0210",
        LICENSE_EDITION_NOT_FOUND,
    ),
];

/// The licensed Amazon EC2 instances of one account at the endpoint of `region`, in
/// instance-id order — the order every reader reports and pages them in, so a page boundary
/// is stable across calls.
///
/// An instance's license becomes an analysed resource only once the analysis has something to
/// report it from: the account is enrolled and the analysis its enrollment started is due
/// ([`Enrollment::analysis_visible`], the gate every reader of this service applies), a
/// CloudWatch Application Insights component groups the instance under a tier that names the
/// licensed product ([`SQL_SERVER_TIERS`]), Amazon EC2 still holds the instance in this
/// endpoint's Region and is RUNNING it, and its instance type is one the Amazon EC2 catalog
/// publishes cores for — the basis a per-core license is charged on, so the one figure the
/// analysis cannot do without. An instance that fails any of those is absent from the answer
/// rather than reported with an invented license.
///
/// What the metric source REPORTS about an instance is a different question from whether it
/// watches one at all: an instance whose application is not monitoring it is still a licensed
/// instance, reported with the `InsufficientMetrics` finding Compute Optimizer answers "when
/// Compute Optimizer detects that your CloudWatch Application Insights isn't enabled or is
/// enabled with insufficient permissions" ([`ObservedLicensedInstance::finding`]).
///
/// Two bounded passes, each under ONE store's lock: WHICH instances a licensed-workload
/// application watches, and what it reports about each, is snapshotted from the Application
/// Insights store, and then the configuration of each of those instances is read from the
/// Amazon EC2 store.
pub fn analysed_licenses<Eng: Send + Sync + 'static>(
    engine: &Eng,
    store: &ComAmazonawsComputeoptimizerComputeoptimizerserviceState,
    region: &str,
    account_id: &str,
    now: f64,
) -> Vec<ObservedLicensedInstance> {
    // The gate every recommendation reader applies, ahead of any inventory read: an account
    // that never opted in, one that opted out and one that has just opted in hold no analysis
    // at all, whatever their inventory holds.
    if !store.enrollment.analysis_visible() {
        return Vec::new();
    }
    // The inventory holds the resources of the ONE account this emulator presents
    // ([`engine::emulator_account_id`]), so an account the request named that is not it — a
    // member account of the organization this service records — runs no instance here and has
    // no inventory swept on its behalf.
    if account_id != ::engine::emulator_account_id() {
        return Vec::new();
    }
    // An emulator that does not hold the Amazon EC2 inventory, or the metric source the
    // license analysis reads, has no license to analyse — the same answer as an account that
    // runs no licensed instance — rather than a recommendation computed from an input nothing
    // provided.
    let (Some(inventory), Some(watchers)) = (
        ec2::state::service_state(engine),
        application_insights::state::service_state(engine),
    ) else {
        return Vec::new();
    };
    // Pass one, under the Application Insights store's lock alone: the instances of this
    // Region a licensed-workload application watches, and what it reports about each, as of
    // the one instant this analysis reads the clock at ([`live_instant`]). The lock is
    // released before the Amazon EC2 inventory is read.
    let watched = watched_licenses(&watchers.lock(), region, account_id, live_instant(now));
    // Pass two, under the Amazon EC2 store's lock alone: what each of those instances runs.
    let inventory = inventory.lock();
    watched
        .into_values()
        .filter_map(|watched| observed_license(&inventory, watched, region, account_id))
        .collect()
}

/// The instant `now` — the seconds-since-the-epoch reading every analysis of this service is
/// given — names on the system clock, which is the clock another service's record states a due
/// instant on. The process's own reading where that figure names no instant at all.
fn live_instant(now: f64) -> SystemTime {
    ::std::time::Duration::try_from_secs_f64(now)
        .map_or_else(|_| SystemTime::now(), |since_epoch| SystemTime::UNIX_EPOCH + since_epoch)
}

/// One instance a licensed-workload application watches, as CloudWatch Application Insights
/// describes it: the parts of that record the analysis reads, taken while that store's lock is
/// held so the lock is not held while anything else is read.
#[derive(Debug, Clone)]
struct WatchedLicense {
    /// The EC2 instance id, which is this analysis's key.
    instance_id: String,
    /// The resource group of the application that watches it, which is what the reported
    /// metric source names ([`ObservedLicensedInstance::metrics_source`]).
    resource_group: String,
    /// What that application reports for the instance.
    application_insights: ApplicationInsights,
    /// The lowest edition whose feature set covers the workload the component's tier names
    /// ([`SQL_SERVER_TIERS`]).
    edition_in_use: &'static str,
}

/// The instances of `region` a licensed-workload Application Insights application watches, by
/// instance id, up to [`MAX_ANALYSED_LICENSES`].
///
/// Keyed by instance id so the sweep reports one license per instance in one order, stable
/// across calls, whatever order the applications and their components are held in; the rows
/// KEPT are the lowest ids, and an instance above the ceiling costs one comparison rather
/// than a row, so neither the rows nor the allocation behind them grows with the stores. An
/// instance two applications watch is the one license of that instance: the first application
/// that names it is its metric source, in the resource-group order that store holds.
fn watched_licenses(
    watchers: &application_insights::state::ComAmazonawsApplicationinsightsEc2windowsbarleyserviceState,
    region: &str,
    account_id: &str,
    now: SystemTime,
) -> BTreeMap<String, WatchedLicense> {
    let mut watched: BTreeMap<String, WatchedLicense> = BTreeMap::new();
    for application in watchers.applications.values() {
        if application.account_id != account_id {
            continue;
        }
        for component in application.components.values() {
            let Some(edition_in_use) = tier_edition_in_use(&component.tier) else {
                continue;
            };
            let application_insights = metric_source_state(application, component, now);
            for resource_arn in component
                .resource_list
                .iter()
                .take(MAX_WATCHED_RESOURCES_PER_COMPONENT)
            {
                let Some(instance_id) = watched_instance_id(resource_arn, region, account_id)
                else {
                    continue;
                };
                // The ceiling of the sweep: once this many rows are held, an instance whose
                // id sits past the last of them is no row at all.
                if watched.len() >= MAX_ANALYSED_LICENSES
                    && watched
                        .last_key_value()
                        .is_some_and(|(held, _)| held.as_str() <= instance_id)
                {
                    continue;
                }
                watched
                    .entry(instance_id.to_string())
                    .or_insert_with(|| WatchedLicense {
                        instance_id: instance_id.to_string(),
                        resource_group: application.resource_group_name.clone(),
                        application_insights,
                        edition_in_use,
                    });
                if watched.len() > MAX_ANALYSED_LICENSES {
                    watched.pop_last();
                }
            }
        }
    }
    watched
}

/// The edition whose feature set covers the workload a component's `Tier` names, or `None`
/// for a tier that names no license this service analyses ([`SQL_SERVER_TIERS`]).
fn tier_edition_in_use(tier: &str) -> Option<&'static str> {
    SQL_SERVER_TIERS
        .iter()
        .find(|(named, _)| *named == tier)
        .map(|(_, edition_in_use)| *edition_in_use)
}

/// What the Application Insights application `application` reports for the instances its
/// component `component` groups, as the three states `LicenseRecommendation$finding` and its
/// reason codes distinguish.
///
/// A component is monitored once its configuration says so, and the application is `ACTIVE`
/// once onboarding has finished and any of its components is monitored — that service's own
/// readings of its own records (`Application::life_cycle`), read here and never recomputed. So
/// a component nothing has configured for monitoring, and one whose application has not
/// finished onboarding, is a metric source that "isn't enabled or is enabled with insufficient
/// permissions"; and an application that records a user-side issue blocking its monitoring
/// (`ApplicationInfo$remarks`) is one answering with an error rather than with the license
/// metrics the analysis reads.
fn metric_source_state(
    application: &application_insights::state::Application,
    component: &application_insights::state::Component,
    now: SystemTime,
) -> ApplicationInsights {
    if !component.monitor
        || application.life_cycle(now) != application_insights::state::LIFE_CYCLE_ACTIVE
    {
        return ApplicationInsights::InvalidSetup;
    }
    if application
        .remarks
        .as_deref()
        .is_some_and(|remarks| !remarks.is_empty())
    {
        return ApplicationInsights::Failing;
    }
    ApplicationInsights::Reporting
}

/// The EC2 instance id one resource of a component names, or `None` for a resource that is
/// not an instance of `region` owned by `account_id` — a resource of another kind, of another
/// Region or of another account is no license of this endpoint's answer.
fn watched_instance_id<'a>(
    resource_arn: &'a str,
    region: &str,
    account_id: &str,
) -> Option<&'a str> {
    let parsed = parse_arn(resource_arn)?;
    if parsed.service != "ec2" || parsed.region != region || parsed.account_id != account_id {
        return None;
    }
    let instance_id = parsed.resource.strip_prefix("instance/")?;
    (!instance_id.is_empty()).then_some(instance_id)
}

/// One watched instance as the license observation this service reports, or `None` for an
/// instance it has no license configuration to report (see [`analysed_licenses`]).
///
/// Every member comes off the record of the service that OWNS the instance: the instance type
/// and the tags are Amazon EC2's own, the cores are the ones that instance runs
/// (`Instance$CpuOptions`, which is the launch's own core count where it named one and the
/// instance type's published cores otherwise), the operating system is "the platform details
/// associated with the billing code of the AMI" it was launched from, and the license model
/// and edition are what that billing code says AWS licenses through the instance's hour
/// ([`SQL_SERVER_BILLING_PLATFORMS`]).
fn observed_license(
    inventory: &ec2::state::ComAmazonawsEc2Amazonec2State,
    watched: WatchedLicense,
    region: &str,
    account_id: &str,
) -> Option<ObservedLicensedInstance> {
    let record = inventory.instances.get(&watched.instance_id)?;
    if instance_region(record) != region {
        return None;
    }
    // Compute Optimizer analyses the workload an instance is RUNNING, so an instance whose
    // guest is not up — one still starting, one stopped, one on its way out — is not one the
    // analysis has a licensed workload for. The state is the Amazon EC2 store's own, settled
    // by that service's clock; this only reads it.
    if instance_state(record, ::std::time::Instant::now())
        != ec2::state::InstanceStateName::Running
    {
        return None;
    }
    let number_of_cores = instance_cores(record)?;
    // "The platform details associated with the billing code of the AMI" state the operating
    // system of the instance and, where its hour includes one, the commercial software license
    // behind it; the license is reported in members of its own, so what is reported as the
    // operating system is the platform without that clause ([`billing_operating_system`]).
    let platform_details = inventory.instance_platform_details(record.image_id.as_deref());
    let usage_operation = record
        .image_id
        .as_deref()
        .and_then(|image_id| inventory.images.get(image_id))
        .and_then(|image| image.usage_operation.clone());
    let billed_edition = billed_license_edition(&platform_details, usage_operation.as_deref());
    Some(ObservedLicensedInstance {
        instance_id: watched.instance_id,
        account_id: account_id.to_string(),
        instance_type: record.instance_type.clone(),
        number_of_cores,
        operating_system: billing_operating_system(&platform_details).to_string(),
        license_name: LICENSE_NAME_SQL_SERVER.to_string(),
        // The edition AWS licenses through the hour where it licenses one, and otherwise an
        // edition this analysis found no license for: a license AWS does not bill the
        // instance for is one the customer BROUGHT, whose edition no record of the account
        // states, so the API's own `NoLicenseEditionFound` is reported rather than a guess.
        license_edition: billed_edition
            .unwrap_or(LICENSE_EDITION_NOT_FOUND)
            .to_string(),
        license_model: if billed_edition.is_some() {
            LICENSE_MODEL_LICENSE_INCLUDED.to_string()
        } else {
            LICENSE_MODEL_BRING_YOUR_OWN.to_string()
        },
        application_insights: watched.application_insights,
        application_insights_resource_group: Some(watched.resource_group),
        edition_in_use: watched.edition_in_use.to_string(),
        tags: record
            .tags
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
    })
}

/// "The current number of cores associated with the instance"
/// (`LicenseConfiguration$numberOfCores`), or `None` for an instance whose cores this emulator
/// holds no figure for — which a per-core license can be charged on no basis at all, and so has
/// no license configuration to report.
///
/// Read through Amazon EC2's ONE reading of an instance's CPU topology
/// (`InstanceDetail::cpu_options`): the core count its LAUNCH asked for, and the cores its
/// instance type comes with when the launch named none — so what this service charges a
/// license on and what `DescribeInstances` reports for the same instance cannot disagree.
fn instance_cores(record: &ec2::state::InstanceRecord) -> Option<i32> {
    record
        .detail
        .cpu_options(&record.instance_type)
        .and_then(|options| options.core_count)
        .filter(|cores| *cores > 0)
}

/// The operating system a billing platform names: the platform without the licensed-software
/// clause behind it.
///
/// Amazon's billing-code table words the platform of an hour that includes a commercial
/// software license as "<operating system> with <software>" ("Windows with SQL Server
/// Enterprise"), and the license that clause names is reported in members of its own
/// ([`SQL_SERVER_BILLING_PLATFORMS`]), so "the operating system of the instance"
/// (`LicenseConfiguration$operatingSystem`) is what stands in front of it. A platform that
/// names no such software is the operating system itself.
fn billing_operating_system(platform_details: &str) -> &str {
    platform_details
        .split_once(" with ")
        .map_or(platform_details, |(operating_system, _)| operating_system)
}

/// The `LicenseEdition` of the SQL Server license an instance's hour INCLUDES, or `None` for
/// an hour that includes none ([`SQL_SERVER_BILLING_PLATFORMS`]).
///
/// Both fields of the AMI's billing pair are read, because either on its own identifies the
/// row: an image whose platform details name the licensed software carries that row's edition,
/// and so does one whose usage operation is that row's billing code.
fn billed_license_edition(
    platform_details: &str,
    usage_operation: Option<&str>,
) -> Option<&'static str> {
    SQL_SERVER_BILLING_PLATFORMS
        .iter()
        .find(|(platform, operation, _)| {
            *platform == platform_details || usage_operation == Some(*operation)
        })
        .map(|(_, _, edition)| *edition)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tiers a license is analysed for are `Tier` values of the metric source's own
    /// vocabulary, and each names an edition the API can report.
    #[test]
    fn every_analysed_tier_is_a_modelled_tier_at_a_reportable_edition() {
        for (tier, edition_in_use) in SQL_SERVER_TIERS {
            assert!(
                application_insights::ops::types::TIER_VALUES.contains(tier),
                "case {tier:?}: a license is analysed for a modelled Tier, got {:?}",
                application_insights::ops::types::TIER_VALUES
            );
            assert!(
                license_edition_rank(edition_in_use).is_some(),
                "case {tier:?}: the edition a tier's workload uses is one the analysis can \
                 compare, got {edition_in_use:?}"
            );
        }
    }

    /// Both fields of an AMI's billing pair resolve the same row, and a pair that names no
    /// licensed software resolves none.
    #[test]
    fn a_billing_platform_resolves_the_license_edition_its_hour_includes() {
        // Each case: the platform details, the usage operation and the edition the hour
        // licenses — rows of the billing table, a Web edition the API cannot name, and the
        // platforms of an hour that includes no license of this product at all.
        let cases: &[(&str, Option<&str>, Option<&str>)] = &[
            (
                "Windows with SQL Server Enterprise",
                None,
                Some(LICENSE_EDITION_ENTERPRISE),
            ),
            (
                "Windows",
                Some("RunInstances:0102"),
                Some(LICENSE_EDITION_ENTERPRISE),
            ),
            (
                "Windows",
                Some("RunInstances:0006"),
                Some(LICENSE_EDITION_STANDARD),
            ),
            (
                "Linux/UNIX",
                Some("RunInstances:0100"),
                Some(LICENSE_EDITION_ENTERPRISE),
            ),
            (
                "RHEL with SQL Server Standard",
                None,
                Some(LICENSE_EDITION_STANDARD),
            ),
            (
                "Windows with SQL Server Web",
                None,
                Some(LICENSE_EDITION_NOT_FOUND),
            ),
            ("Windows", Some("RunInstances:0002"), None),
            ("Linux/UNIX", Some("RunInstances"), None),
            ("Red Hat Enterprise Linux", Some("RunInstances:0010"), None),
            ("Windows BYOL", Some("RunInstances:0800"), None),
        ];
        for (platform_details, usage_operation, expected) in cases {
            let actual = billed_license_edition(platform_details, *usage_operation);
            assert_eq!(
                actual, *expected,
                "case {platform_details:?}/{usage_operation:?}: expected {expected:?}, got \
                 {actual:?}"
            );
        }
    }

    /// Only an EC2 instance of this endpoint's Region and the account asked about is a license
    /// of its answer.
    #[test]
    fn only_this_regions_own_instances_are_watched_licenses() {
        let account = ::engine::emulator_account_id();
        // Each case: what the component's resource list holds, and the instance id it names
        // for the us-east-1 endpoint of this account.
        let cases: &[(&str, Option<&str>)] = &[
            (
                "arn:aws:ec2:us-east-1:ACCOUNT:instance/i-0123456789abcdef0",
                Some("i-0123456789abcdef0"),
            ),
            // Another Region's instance, another account's instance, another resource kind,
            // an instance ARN with no id and a value that is no ARN at all.
            (
                "arn:aws:ec2:eu-west-2:ACCOUNT:instance/i-0123456789abcdef0",
                None,
            ),
            (
                "arn:aws:ec2:us-east-1:210987654321:instance/i-0123456789abcdef0",
                None,
            ),
            (
                "arn:aws:ec2:us-east-1:ACCOUNT:volume/vol-0123456789abcdef0",
                None,
            ),
            ("arn:aws:ec2:us-east-1:ACCOUNT:instance/", None),
            ("i-0123456789abcdef0", None),
        ];
        for (resource, expected) in cases {
            let resource_arn = resource.replace("ACCOUNT", account);
            let actual = watched_instance_id(&resource_arn, "us-east-1", account);
            assert_eq!(
                actual, *expected,
                "case {resource_arn:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
