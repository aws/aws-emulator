// SPDX-License-Identifier: CC0-1.0

//! What a `SwapEnvironmentCNAMEs` leaves `CheckDNSAvailability` reporting, over
//! this service's awsQuery surface.
//!
//! RULE: a CNAME prefix is RESERVED by the environment whose own launch took it,
//! and by nothing else — so `CheckDNSAvailability` answers `Available=false` and
//! reports no `FullyQualifiedCNAME` for it exactly while that environment lives
//! and still carries the name it took. A `SwapEnvironmentCNAMEs` exchanges the two
//! environments' NAMES without transferring either prefix's reservation: after it
//! BOTH prefixes are available again — each name is served by the environment that
//! received it, while neither side reserves the prefix it launched with — and a
//! prefix no swap touched keeps its reservation until its own environment is
//! terminated.
//!
//! The create is held to the same claim: a prefix `CheckDNSAvailability` reports
//! unavailable is one `CreateEnvironment` refuses, and one it reports available is
//! one a launch may take.
//!
//! The rows span what the rule generalises over: which member the swap selects
//! each side by (id or name), which of the two prefixes is asked about, the case
//! the prefix is spelled in (DNS compares names case-insensitively), the Region
//! the name is asked about, a prefix no swap touched, and how many times the pair
//! has been swapped.

use crate::lifecycle::{
    assert_published_cname, assert_reserved_cname, wait_for_status, Answer, Emulator,
    SOLUTION_STACK, TEST_REGION,
};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application every case is created under.
const APPLICATION: &str = "cname-app";

/// A Region other than the one the environments below are created in: the same
/// prefix names a different CNAME there, so nothing reserves that one.
const OTHER_REGION: &str = "eu-central-1";

/// How a swap names the pair of environments it exchanges.
#[derive(Debug, Clone, Copy)]
enum SelectBy {
    Id,
    Name,
}

/// One row: how the pair is selected, and the two environments it swaps.
struct Row {
    case: &'static str,
    select_by: SelectBy,
    source: &'static str,
    destination: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a pair selected by environment id",
            select_by: SelectBy::Id,
            source: "blue-by-id",
            destination: "green-by-id",
        },
        Row {
            case: "a pair selected by environment name",
            select_by: SelectBy::Name,
            source: "blue-by-name",
            destination: "green-by-name",
        },
    ]
}

/// Create the environment `name` taking the CNAME `prefix` forms, wait for the
/// provisioning the launch started, and answer its `EnvironmentId`, the `CNAME` it
/// publishes — held to its form, since only the service can mint the address that
/// value carries — and the NAME that prefix reserved, read off the service while it
/// was still free, which is the name a refusal of that prefix then quotes.
async fn create(
    emulator: &Emulator,
    case: &str,
    name: &str,
    prefix: &str,
) -> (String, String, String) {
    let reserved = checked(emulator, case, TEST_REGION, prefix)
        .await
        .expect("FullyQualifiedCNAME", case)
        .to_string();
    let created = emulator
        .call(
            "CreateEnvironment",
            &[
                ("ApplicationName", APPLICATION),
                ("EnvironmentName", name),
                ("SolutionStackName", SOLUTION_STACK.as_str()),
                ("CNAMEPrefix", prefix),
            ],
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected 200 from CreateEnvironment, got {} and body {}",
        created.status, created.body
    );
    let environment_id = created.expect("EnvironmentId", case).to_string();
    // The launch published the address the name it took is served at; the wait is
    // for the environment to become available, which is the state the rows below
    // act on.
    wait_for_status(emulator, case, name, eb::state::STATUS_READY).await;
    let cname = reported_cname(emulator, case, &environment_id).await;
    assert_published_cname(case, &cname, TEST_REGION, prefix);
    (environment_id, cname, reserved)
}

/// What `CheckDNSAvailability` answers for `prefix` in `region`.
async fn checked(emulator: &Emulator, case: &str, region: &str, prefix: &str) -> Answer {
    let answer = emulator
        .call_in_region(region, "CheckDNSAvailability", &[("CNAMEPrefix", prefix)])
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200 from CheckDNSAvailability, got {} and body {}",
        answer.status, answer.body
    );
    answer
}

/// Assert that `prefix` reports UNAVAILABLE in `TEST_REGION` and that the report
/// reserves no name for this caller, which is the pair the rule states together.
async fn assert_held(emulator: &Emulator, case: &str, prefix: &str, why: &str) {
    let answer = checked(emulator, case, TEST_REGION, prefix).await;
    assert_eq!(
        answer.expect("Available", case),
        "false",
        "case {case:?}: {why} ({prefix}), got {}",
        answer.body
    );
    assert!(
        answer.value("FullyQualifiedCNAME").is_none(),
        "case {case:?}: a prefix that is not available reserves no name ({prefix}), got {}",
        answer.body
    );
}

/// Assert that `prefix` reports AVAILABLE in `region` and names the CNAME it
/// would reserve, which is the pair the rule states together.
async fn assert_free(emulator: &Emulator, case: &str, region: &str, prefix: &str, why: &str) {
    let answer = checked(emulator, case, region, prefix).await;
    assert_eq!(
        answer.expect("Available", case),
        "true",
        "case {case:?}: {why} ({prefix}), got {}",
        answer.body
    );
    // The CNAME it would reserve is the bare name that prefix forms in that
    // Region — the name the environment taking it then publishes under a label of
    // its own — so the report is held to that form.
    assert_reserved_cname(
        case,
        answer.expect("FullyQualifiedCNAME", case),
        region,
        prefix,
    );
}

/// The CNAME `DescribeEnvironments` reports for the environment `environment_id`.
async fn reported_cname(emulator: &Emulator, case: &str, environment_id: &str) -> String {
    let described = emulator
        .call(
            "DescribeEnvironments",
            &[("EnvironmentIds.member.1", environment_id)],
        )
        .await;
    described
        .expect("Environments/member/CNAME", case)
        .to_string()
}

/// Swap the pair of environments `row` names.
async fn swap(emulator: &Emulator, row: &Row, source_id: &str, destination_id: &str) {
    let params: Vec<(&str, &str)> = match row.select_by {
        SelectBy::Id => vec![
            ("SourceEnvironmentId", source_id),
            ("DestinationEnvironmentId", destination_id),
        ],
        SelectBy::Name => vec![
            ("SourceEnvironmentName", row.source),
            ("DestinationEnvironmentName", row.destination),
        ],
    };
    let swapped = emulator.call("SwapEnvironmentCNAMEs", &params).await;
    assert_eq!(
        swapped.status, 200,
        "case {:?}: expected 200 from SwapEnvironmentCNAMEs, got {} and body {}",
        row.case, swapped.status, swapped.body
    );
}

/// Create the application every row below works under.
async fn create_application(emulator: &Emulator, case: &str) {
    let created = emulator
        .call("CreateApplication", &[("ApplicationName", APPLICATION)])
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected 200 from CreateApplication, got {} and body {}",
        created.status, created.body
    );
}

/// Try to create an environment under `prefix`, and answer what the service said.
async fn create_under(emulator: &Emulator, name: &str, prefix: &str) -> Answer {
    emulator
        .call(
            "CreateEnvironment",
            &[
                ("ApplicationName", APPLICATION),
                ("EnvironmentName", name),
                ("SolutionStackName", SOLUTION_STACK.as_str()),
                ("CNAMEPrefix", prefix),
            ],
        )
        .await
}

#[tokio::test]
async fn a_swap_releases_both_prefixes_and_leaves_an_untouched_one_reserved() {
    let emulator = Emulator::new();
    create_application(&emulator, "setup").await;

    for row in rows() {
        let case = row.case;
        let source_prefix = format!("{}-prefix", row.source);
        let destination_prefix = format!("{}-prefix", row.destination);
        let (source_id, source_cname, _source_reserved) =
            create(&emulator, case, row.source, &source_prefix).await;
        let (destination_id, destination_cname, _destination_reserved) =
            create(&emulator, case, row.destination, &destination_prefix).await;
        // An environment no swap touches, so what the swap leaves is asserted
        // beside a reservation nothing moved.
        let untouched_prefix = format!("{}-untouched", row.source);
        let (untouched_id, untouched_cname, untouched_reserved) = create(
            &emulator,
            case,
            &format!("{}-untouched", row.source),
            &untouched_prefix,
        )
        .await;

        // Each environment reserves the prefix its own launch took, so none of
        // the three is available before the swap.
        for prefix in [&source_prefix, &destination_prefix, &untouched_prefix] {
            assert_held(
                &emulator,
                case,
                prefix,
                "a prefix the environment that took it still reserves must report unavailable",
            )
            .await;
        }

        swap(&emulator, &row, &source_id, &destination_id).await;

        // Each environment now answers at the address the OTHER's name is served
        // at...
        assert_eq!(
            reported_cname(&emulator, case, &source_id).await,
            destination_cname,
            "case {case:?}: the swap must hand the source the destination's CNAME"
        );
        assert_eq!(
            reported_cname(&emulator, case, &destination_id).await,
            source_cname,
            "case {case:?}: the swap must hand the destination the source's CNAME"
        );
        // ... while neither prefix's RESERVATION travelled with the name, so both
        // prefixes are available again. Asked in the case the caller wrote it in
        // too, since DNS compares names case-insensitively.
        for prefix in [
            source_prefix.clone(),
            destination_prefix.clone(),
            source_prefix.to_uppercase(),
            destination_prefix.to_uppercase(),
        ] {
            assert_free(
                &emulator,
                case,
                TEST_REGION,
                &prefix,
                "a prefix the swap exchanged away reserves nothing any more",
            )
            .await;
        }
        // The prefix no swap touched is still reserved by the environment that
        // took it, and that environment still answers at its own name.
        assert_held(
            &emulator,
            case,
            &untouched_prefix,
            "a prefix no swap touched keeps its reservation",
        )
        .await;
        assert_eq!(
            reported_cname(&emulator, case, &untouched_id).await,
            untouched_cname,
            "case {case:?}: the untouched environment keeps its own CNAME"
        );
        // The Region is part of the name, so the same prefix is another CNAME
        // elsewhere and no launch in this Region reserves that one.
        assert_free(
            &emulator,
            case,
            OTHER_REGION,
            &source_prefix,
            "the same prefix in another Region is another name nothing reserves",
        )
        .await;

        // The create is held to the same claim as the report: a prefix reported
        // available is one a launch may take...
        let recycled = create_under(
            &emulator,
            &format!("{}-recycled", row.source),
            &source_prefix,
        )
        .await;
        assert_eq!(
            recycled.status, 200,
            "case {case:?}: expected a launch to be able to take a prefix the swap released, \
             got {} and body {}",
            recycled.status, recycled.body
        );
        // ... and the prefix no swap touched is one it refuses, quoting the name
        // the environment reserving it carries.
        let taken = create_under(
            &emulator,
            &format!("{}-intruder", row.source),
            &untouched_prefix,
        )
        .await;
        assert_eq!(
            taken.status, 400,
            "case {case:?}: expected the create to refuse a prefix an environment reserves, \
             got {} and body {}",
            taken.status, taken.body
        );
        let expected = format!("DNS name ({untouched_reserved}) is not available.");
        assert_eq!(
            taken.error_message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            taken.error_message()
        );

        // Swapping again exchanges the names back and reserves neither prefix:
        // both go on reporting available.
        swap(&emulator, &row, &source_id, &destination_id).await;
        assert_eq!(
            reported_cname(&emulator, case, &source_id).await,
            source_cname,
            "case {case:?}: swapping twice must restore the source's CNAME"
        );
        for prefix in [&destination_prefix] {
            assert_free(
                &emulator,
                case,
                TEST_REGION,
                prefix,
                "a second swap exchanges the names back and reserves neither",
            )
            .await;
        }
    }
}

/// Checking a prefix a swap released neither takes it nor gives it away: a report
/// changes nothing a later caller sees.
#[tokio::test]
async fn checking_a_swapped_prefix_changes_nothing() {
    let emulator = Emulator::new();
    let case = "a swapped prefix read twice";
    create_application(&emulator, case).await;
    let (source_id, blue_cname, _blue_reserved) =
        create(&emulator, case, "blue", "blue-prefix").await;
    let (destination_id, green_cname, _green_reserved) =
        create(&emulator, case, "green", "green-prefix").await;
    let swapped = emulator
        .call(
            "SwapEnvironmentCNAMEs",
            &[
                ("SourceEnvironmentId", source_id.as_str()),
                ("DestinationEnvironmentId", destination_id.as_str()),
            ],
        )
        .await;
    assert_eq!(
        swapped.status, 200,
        "case {case:?}: expected 200 from SwapEnvironmentCNAMEs, got {} and body {}",
        swapped.status, swapped.body
    );

    for round in 0..3 {
        assert_free(
            &emulator,
            case,
            TEST_REGION,
            "blue-prefix",
            &format!("round {round} must still report the released prefix available"),
        )
        .await;
    }
    // And the environments are exactly as the swap left them.
    assert_eq!(
        reported_cname(&emulator, case, &source_id).await,
        green_cname,
        "case {case:?}: the reads must not move either CNAME"
    );
    assert_eq!(
        reported_cname(&emulator, case, &destination_id).await,
        blue_cname,
        "case {case:?}: the reads must not move either CNAME"
    );
}

/// A prefix NO swap touched is reserved until its own environment is terminated —
/// the other half of the rule, and the half a launch is held to.
#[tokio::test]
async fn a_prefix_no_swap_touched_is_free_again_once_its_environment_is_terminated() {
    let emulator = Emulator::new();
    let case = "a prefix released by a termination";
    create_application(&emulator, case).await;
    let (environment_id, _old_cname, old_reserved) =
        create(&emulator, case, "cut-over-old", "cut-over-old-prefix").await;
    // Nothing has swapped this environment's name away, so it still reserves the
    // prefix its launch took and a launch asking for it is refused for the name
    // that prefix forms.
    assert_held(
        &emulator,
        case,
        "cut-over-old-prefix",
        "the environment that took the prefix reserves it",
    )
    .await;
    let refused = create_under(&emulator, "cut-over-intruder", "cut-over-old-prefix").await;
    assert_eq!(
        refused.status, 400,
        "case {case:?}: a launch must not take a prefix an environment reserves, got {} and \
         body {}",
        refused.status, refused.body
    );
    let expected = format!("DNS name ({old_reserved}) is not available.");
    assert_eq!(
        refused.error_message(),
        expected,
        "case {case:?}: expected {expected:?}, got {:?}",
        refused.error_message()
    );

    // The environment reserving it is terminated, so nothing reserves the prefix
    // any more: the next launch may take it. Terminating is a transition the
    // CLOCK completes, so the test waits for the CONDITION.
    let terminated = emulator
        .call(
            "TerminateEnvironment",
            &[("EnvironmentId", environment_id.as_str())],
        )
        .await;
    assert_eq!(
        terminated.status, 200,
        "case {case:?}: expected 200 from TerminateEnvironment, got {} and body {}",
        terminated.status, terminated.body
    );
    wait_for_status(
        &emulator,
        case,
        "cut-over-old",
        eb::state::STATUS_TERMINATED,
    )
    .await;
    assert_free(
        &emulator,
        case,
        TEST_REGION,
        "cut-over-old-prefix",
        "a prefix no live environment reserves is free again",
    )
    .await;

    let relaunched = create_under(&emulator, "cut-over-recycled", "cut-over-old-prefix").await;
    assert_eq!(
        relaunched.status, 200,
        "case {case:?}: a launch must be able to reserve a prefix nothing holds, got {} and \
         body {}",
        relaunched.status, relaunched.body
    );
    // The launch TOOK it, so the prefix reports unavailable again from this
    // call onwards.
    assert_held(
        &emulator,
        case,
        "cut-over-old-prefix",
        "the launch that took the free prefix reserves it again",
    )
    .await;
}
