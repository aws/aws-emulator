// SPDX-License-Identifier: CC0-1.0

//! How `DescribeImages` answers the filters that select on an AMI's BILLING PLATFORM, on the
//! Amazon Inspector SCAN RESULTS of the AMI, and on the ORGANIZATION PATH of the account that
//! owns it — driven over the wire the service speaks (`ec2Query`, answered with XML).
//!
//! THE RULE UNDER TEST: the operation accepts every filter name it publishes and selects by
//! comparing the caller's values against the value the report itself carries for the attribute
//! that name describes, so an image carrying NO value for the attribute is selected by no value
//! at all — which is how an AMI nothing has scanned is left out of a scan-result filter rather
//! than reported beside the scanned ones. A name the operation does not publish is refused,
//! whether or not an image would have matched it.
//!
//! The filter names are the catalog the operation publishes, read from the model:
//!
//! ```text
//! smithy_query(query="doc",shape="DescribeImagesRequest",member="Filters",model_path="services/service-com-amazonaws-ec2-amazonec2/smithy-model/com-amazonaws-ec2-amazonec2.json")
//! ```
//!
//! Every row below is one input along what the rule generalises over — which attribute, which
//! value, a wildcard beside a literal, an attribute the image carries nothing for — and the
//! rows reach names the reported defect never mentioned (the scan date, each fix-available
//! instant, the organization path), not only the two it did.
//!
//! The severity words are the catalog `ScanResults$HighestFindingSeverityLabel` publishes
//! (`informational` | `low` | `medium` | `high` | `critical`).

use std::collections::BTreeMap;

use ec2::ops::types::{OwnerOrganizationPath, ScanResults};
use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, IMAGE_PLATFORM_WINDOWS, ImageSpec,
    PLATFORM_DETAILS_LINUX, PLATFORM_DETAILS_WINDOWS,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{elements, error_code, error_message, filters};

/// The Region every call here is signed for. The image store is per account rather than per
/// Region, so the Region only selects the ec2Query envelope.
const REGION: &str = "us-east-1";

/// The billing platform details of a Red Hat image, as EC2 publishes that value beside the
/// Linux and Windows ones this crate holds.
const PLATFORM_DETAILS_RHEL: &str = "Red Hat Enterprise Linux";

/// The instant Amazon Inspector last scanned the scanned image, in the spelling the report
/// carries it in.
const SCAN_DATE: &str = "2026-03-04T05:06:07Z";

/// The instant a fix became available for that image's highest finding.
const FIX_AVAILABLE_SINCE: &str = "2026-03-05T06:07:08Z";

/// The organization path of the account that owns the shared image, in the format the
/// `aws:PrincipalOrgPaths` condition key uses (`OwnerOrganizationPath$Path`).
const ORGANIZATION_PATH: &str = "o-123/r-xxx/ou-def/ou-abc/";

/// A modelled timestamp parsed from an ISO 8601 UTC literal.
fn timestamp(value: &str) -> ::aws_smithy_types::DateTime {
    ::aws_smithy_types::DateTime::from_str(value, ::aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_else(|error| panic!("{value} must parse as a timestamp: {error}"))
}

/// The images this suite seeds beside the published catalog: they differ along the billing
/// platform, whether anything has scanned them, and whether their owner is in an organization.
fn seeded_specs() -> Vec<ImageSpec> {
    vec![
        ImageSpec {
            name: "billing-windows-image".to_string(),
            description: "An image billed as Windows".to_string(),
            platform: Some(IMAGE_PLATFORM_WINDOWS.to_string()),
            platform_details: PLATFORM_DETAILS_WINDOWS.to_string(),
            ..ImageSpec::default()
        },
        ImageSpec {
            name: "billing-rhel-image".to_string(),
            description: "An image billed as Red Hat Enterprise Linux".to_string(),
            platform_details: PLATFORM_DETAILS_RHEL.to_string(),
            ..ImageSpec::default()
        },
        ImageSpec {
            name: "scanned-image".to_string(),
            description: "An image Amazon Inspector has scanned".to_string(),
            platform_details: PLATFORM_DETAILS_LINUX.to_string(),
            ..ImageSpec::default()
        },
        ImageSpec {
            name: "unscanned-image".to_string(),
            description: "An image nothing has scanned".to_string(),
            platform_details: PLATFORM_DETAILS_LINUX.to_string(),
            ..ImageSpec::default()
        },
        ImageSpec {
            name: "organization-shared-image".to_string(),
            description: "An image whose owner is in an organization".to_string(),
            platform_details: PLATFORM_DETAILS_LINUX.to_string(),
            ..ImageSpec::default()
        },
    ]
}

/// The seeded store: every seeded image id by name.
struct Seeded {
    ids_by_name: BTreeMap<String, String>,
}

impl Seeded {
    /// The id of one seeded image by name.
    fn id_for(&self, name: &str) -> String {
        self.ids_by_name
            .get(name)
            .unwrap_or_else(|| panic!("{name} must be a seeded image"))
            .clone()
    }

    /// The ids of `names`, sorted, as a response's own order is.
    fn ids_for(&self, names: &[&str]) -> Vec<String> {
        let mut ids: Vec<String> = names.iter().map(|name| self.id_for(name)).collect();
        ids.sort();
        ids
    }

    /// Every seeded id, so an assertion can be narrowed to the images this suite wrote.
    fn all(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.ids_by_name.values().cloned().collect();
        ids.sort();
        ids
    }
}

/// Write the seeded images into the store the way a register operation would, and stamp the
/// members no [`ImageSpec`] carries — the scan results and the owner's organization path —
/// onto the stored images, so each filter has something to select on.
fn seed(engine: &engine::InMemoryEngine) -> Seeded {
    let store = engine.state::<Ec2State>();
    let mut guard = store.lock();
    for spec in seeded_specs() {
        guard.insert_image(spec);
    }
    let ids_by_name: BTreeMap<String, String> = seeded_specs()
        .into_iter()
        .map(|spec| {
            let id = guard
                .images
                .values()
                .find(|image| image.name.as_deref() == Some(spec.name.as_str()))
                .and_then(|image| image.image_id.clone())
                .unwrap_or_else(|| panic!("{} must be in the store", spec.name));
            (spec.name, id)
        })
        .collect();

    let scanned = ids_by_name
        .get("scanned-image")
        .expect("the scanned image must be seeded")
        .clone();
    if let Some(image) = guard.images.get_mut(&scanned) {
        image.scan_results = Some(ScanResults {
            highest_finding_severity_label: Some("high".to_string()),
            finding_scan_date: Some(timestamp(SCAN_DATE)),
            high_fix_available_since: Some(timestamp(FIX_AVAILABLE_SINCE)),
            informational_fix_available_since: None,
            low_fix_available_since: None,
            medium_fix_available_since: None,
            critical_fix_available_since: None,
        });
    }
    let shared = ids_by_name
        .get("organization-shared-image")
        .expect("the shared image must be seeded")
        .clone();
    if let Some(image) = guard.images.get_mut(&shared) {
        image.owner_organization_paths = Some(vec![OwnerOrganizationPath {
            path: Some(ORGANIZATION_PATH.to_string()),
        }]);
    }
    drop(guard);
    Seeded { ids_by_name }
}

/// One `DescribeImages` call carrying `params`, as its HTTP status and XML body.
async fn describe(router: &MultiServiceRouter, params: &[(String, String)]) -> (u16, String) {
    super::ec2_query::call(router, REGION, "DescribeImages", params).await
}

/// The SEEDED image ids a filtered read reported, in the response's own order: the published
/// catalog answers these filters too, and what this suite pins is which of its OWN images each
/// filter selects.
async fn seeded_ids_reported(
    router: &MultiServiceRouter,
    seeded: &Seeded,
    case: &str,
    params: &[(String, String)],
) -> Vec<String> {
    let (status, body) = describe(router, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with body {body}"
    );
    let every_seeded = seeded.all();
    let mut reported: Vec<String> = elements(&body, "imageId")
        .into_iter()
        .filter(|id| every_seeded.contains(id))
        .collect();
    reported.sort();
    reported
}

/// RULE: each published filter name selects the images whose reported attribute matches one of
/// the caller's values, and an image that carries no value for that attribute is selected by
/// none of them.
#[tokio::test]
async fn each_published_filter_selects_by_the_value_the_report_carries() {
    let (router, engine) = super::ec2_query::emulator();
    let seeded = seed(&engine);

    // (case, filter name, values, the seeded images the filter must select)
    let rows: &[(&str, &str, &[&str], &[&str])] = &[
        (
            "the billing platform of a Windows image",
            "platform-details",
            &[PLATFORM_DETAILS_WINDOWS],
            &["billing-windows-image"],
        ),
        (
            "the billing platform of a Linux distribution",
            "platform-details",
            &[PLATFORM_DETAILS_RHEL],
            &["billing-rhel-image"],
        ),
        (
            "two billing platforms at once",
            "platform-details",
            &[PLATFORM_DETAILS_WINDOWS, PLATFORM_DETAILS_RHEL],
            &["billing-windows-image", "billing-rhel-image"],
        ),
        (
            "a billing platform wildcard",
            "platform-details",
            &["Red Hat*"],
            &["billing-rhel-image"],
        ),
        (
            "a billing platform nothing is billed as",
            "platform-details",
            &["SQL Server Enterprise"],
            &[],
        ),
        (
            "the highest finding severity of the scanned image",
            "scan-result.highest-finding-severity-label",
            &["high"],
            &["scanned-image"],
        ),
        (
            "a severity no finding of any image reached",
            "scan-result.highest-finding-severity-label",
            &["critical"],
            &[],
        ),
        (
            "the date of the most recent scan",
            "scan-result.finding-scan-date",
            &[SCAN_DATE],
            &["scanned-image"],
        ),
        (
            "a scan date wildcard",
            "scan-result.finding-scan-date",
            &["2026-03-04T*"],
            &["scanned-image"],
        ),
        (
            "the instant a high-severity fix became available",
            "scan-result.high-fix-available-since",
            &[FIX_AVAILABLE_SINCE],
            &["scanned-image"],
        ),
        (
            "an instant no critical fix was available at",
            "scan-result.critical-fix-available-since",
            &[FIX_AVAILABLE_SINCE],
            &[],
        ),
        (
            "the organization path of the owning account",
            "owner-organization-path",
            &[ORGANIZATION_PATH],
            &["organization-shared-image"],
        ),
        (
            "an organization path wildcard",
            "owner-organization-path",
            &["o-123/*"],
            &["organization-shared-image"],
        ),
        (
            "an organization path no owner carries",
            "owner-organization-path",
            &["o-999/r-yyy/"],
            &[],
        ),
    ];

    for (case, name, values, selected) in rows {
        let params = filters(&[(*name, *values)]);
        let reported = seeded_ids_reported(&router, &seeded, case, &params).await;
        assert_eq!(
            reported,
            seeded.ids_for(selected),
            "case {case:?}: expected the filter {name:?} over {values:?} to select {selected:?}, \
             got {reported:?}"
        );
    }
}

/// RULE: an image nothing has scanned carries no scan result at all, so EVERY scan-result
/// filter leaves it out — whichever value the caller states.
#[tokio::test]
async fn an_unscanned_image_is_selected_by_no_scan_result_value() {
    let (router, engine) = super::ec2_query::emulator();
    let seeded = seed(&engine);
    let unscanned = seeded.id_for("unscanned-image");

    // Every scan-result filter name the operation publishes, each asked with the value the
    // scanned image carries and with one no image carries.
    let names: &[&str] = &[
        "scan-result.highest-finding-severity-label",
        "scan-result.finding-scan-date",
        "scan-result.informational-fix-available-since",
        "scan-result.low-fix-available-since",
        "scan-result.medium-fix-available-since",
        "scan-result.high-fix-available-since",
        "scan-result.critical-fix-available-since",
    ];
    for name in names {
        for value in ["high", SCAN_DATE, FIX_AVAILABLE_SINCE, "*"] {
            let case = format!("{name} over {value:?}");
            let params = filters(&[(*name, &[value])]);
            let reported = seeded_ids_reported(&router, &seeded, &case, &params).await;
            assert!(
                !reported.contains(&unscanned),
                "case {case:?}: expected the unscanned image {unscanned} to be left out, got \
                 {reported:?}"
            );
        }
    }
}

/// RULE: the scan results a filter selects by are the ones the report carries, so the image a
/// scan-result filter selects reports that very severity back — the filter answers off the
/// operation's own report rather than off a second reading of the store.
#[tokio::test]
async fn the_selected_image_reports_the_scan_result_the_filter_asked_for() {
    let (router, engine) = super::ec2_query::emulator();
    let seeded = seed(&engine);

    let params = filters(&[("scan-result.highest-finding-severity-label", &["high"])]);
    let (status, body) = describe(&router, &params).await;
    let case = "the scanned image read back through the filter that selected it";
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with body {body}"
    );
    assert!(
        elements(&body, "imageId").contains(&seeded.id_for("scanned-image")),
        "case {case:?}: expected the scanned image to be reported, got {body}"
    );
    assert_eq!(
        elements(&body, "highestFindingSeverityLabel"),
        vec!["high".to_string()],
        "case {case:?}: expected the report to carry the severity the filter selected on, got \
         {body}"
    );
    assert_eq!(
        elements(&body, "findingScanDate").len(),
        1,
        "case {case:?}: expected the scan date to be reported once, got {body}"
    );
}

/// RULE: a filter name the operation does NOT publish is refused, whether or not an image would
/// have matched it — including a near miss of a published name and a published name in another
/// case, filter names being case-sensitive (`Filter$Name`).
#[tokio::test]
async fn a_filter_name_the_operation_does_not_publish_is_refused() {
    let (router, engine) = super::ec2_query::emulator();
    let _seeded = seed(&engine);

    let names: &[&str] = &[
        "platform-detail",
        "platform-details.name",
        "Platform-Details",
        "scan-result",
        "scan-result.severity",
        "scan-result.highest-finding-severity",
        "SCAN-RESULT.FINDING-SCAN-DATE",
        "owner-organization-paths",
    ];
    for name in names {
        let params = filters(&[(*name, &["anything"])]);
        let (status, body) = describe(&router, &params).await;
        assert_eq!(
            status, 400,
            "case {name:?}: expected HTTP 400, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidParameterValue",
            "case {name:?}: expected InvalidParameterValue, got {body}"
        );
        assert_eq!(
            error_message(&body),
            format!("The filter '{name}' is invalid"),
            "case {name:?}: expected EC2's sentence for an invalid filter, got {:?}",
            error_message(&body)
        );
    }
}
