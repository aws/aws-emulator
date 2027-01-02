// SPDX-License-Identifier: CC0-1.0

//! AWS IoT Core Device Advisor's published default-quota catalog.

use super::*;

/// The `Description` this service publishes for a per-API REQUEST-RATE quota: the requests
/// of the operation the row names that a caller may MAKE each second.
///
/// SOURCE: the recorded default-quota listing of this service code, whose rate rows carry
/// exactly this sentence around the operation's own name — the allowance worded as one the
/// caller makes. It is fixed text around that name, so every row of the class is described
/// through this one function rather than by a sentence written out per row, and it is NOT
/// the sentence other services word the same fact with ([`api_rate_description`],
/// [`request_rate_description`]): pick the one the service's own recorded rows carry.
fn device_advisor_rate_description(api_name: &str) -> String {
    format!("The maximum number of {api_name} API requests you can make per second.")
}

/// One per-API REQUEST-RATE quota of this service: the requests of one Device Advisor
/// operation that may be made per second.
///
/// Every member of such a row but the operation's own name and the limit is the same across
/// the class — counted with the `None` unit, published as a quota that cannot be raised and
/// described by the class's own sentence ([`device_advisor_rate_description`]), which is
/// what the recorded listing of this code states for every rate row — so one constructor
/// fills them and two rows of the class cannot drift apart. The WINDOW AWS publishes these
/// rates over is not among the data available here, so the rows publish none rather than one
/// named in this file.
fn iotdeviceadvisor_api_rate(code: &str, api_name: &str, per_second: f64) -> QuotaRow {
    quota(format!("Rate of {api_name} API requests"), per_second)
        .code(code)
        .fixed()
        .describe(&device_advisor_rate_description(api_name))
}

/// One MQTT CONNECTION plane of this service: the CONNECT requests a test device may send
/// per second against one plane of the test run.
///
/// Every member of such a row but the plane it is counted on is the same across the class —
/// counted with the `None` unit, published as a quota that cannot be raised, and described
/// by the sentence that names where the requests are sent FROM and the plane they are
/// counted per — so one constructor fills them and two rows of the class cannot word the
/// same fact two ways.
///
/// SOURCE: the recorded default-quota listing of this service code, which publishes the
/// per-client-id plane under exactly that name and sentence, and the per-account plane under
/// the same name around its own plane. The per-account row's own SENTENCE is not among the
/// data available here, so it carries the wording of this class around its own plane: a
/// choice of this catalog rather than a published fact, replaced the moment that row's own
/// sentence can be sourced.
fn mqtt_connect_plane(code: &str, counted_plane: &str, per_second: f64) -> QuotaRow {
    quota(
        format!("MQTT CONNECT requests per {counted_plane}"),
        per_second,
    )
    .code(code)
    .fixed()
    .describe(&format!(
        "The maximum number of MQTT Connect requests sent from a test device per second per \
         {counted_plane}."
    ))
}

/// AWS IoT Core Device Advisor's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `iotdeviceadvisor` service code
/// (what `aws service-quotas list-aws-default-service-quotas --service-code
/// iotdeviceadvisor` reports), and the recorded default-quota listing of that code for
/// which `QuotaCode` each quota is published under, the name AWS words it with, its limit,
/// the unit it is measured in, its adjustability and the sentence published under it.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. This
/// service's catalog runs past these rows, and the rest of it names no code this catalog can
/// cite for the quota it names, so those rows are left to the default-quota-set gap rather
/// than published under a code guessed at here.
///
/// Every row of this catalog is published as a quota that cannot be raised, which is what
/// the recorded listing of this code states for them.
pub(in crate::state) fn iotdeviceadvisor_quotas() -> Vec<QuotaRow> {
    vec![
        // The TAGGING path and the READ paths of the Device Advisor API, every one of them
        // published at the per-second allowance this service publishes an API rate at
        // ([`PUBLISHED_API_RATE`]): the figure a source available here states for the
        // tagging, the test-case listing and the run-report read alike, and the figure the
        // suite-run listing and the suite-definition read — whose own limits are not among
        // that data — therefore carry as the class's rather than as a number chosen here.
        iotdeviceadvisor_api_rate("L-038F5083", "TagResource", PUBLISHED_API_RATE),
        iotdeviceadvisor_api_rate("L-3BBA7D5E", "ListSuiteRuns", PUBLISHED_API_RATE),
        // How long ONE test case may run before it fails, which this service publishes
        // MEASURED in seconds rather than counted — the unit the recorded listing carries
        // for it — and words as the time until the case fails.
        quota("Test case execution time", 10_800.0)
            .code("L-3F694CF6")
            .unit("Seconds")
            .fixed()
            .describe("The maximum time until a test case fails if not completed."),
        iotdeviceadvisor_api_rate("L-47C420DE", "GetSuiteDefinition", PUBLISHED_API_RATE),
        // The DEVICES one account may have connected at the same time, counted rather than
        // rated: the devices of ONE TEST SUITE RUN, which is the plane the sentence published
        // under this code states and the plane the row is therefore described by.
        quota("Concurrently connected devices", 1.0)
            .code("L-814F086E")
            .fixed()
            .describe(
                "The maximum number of test devices that can be concurrently connected per \
                 test suite run.",
            ),
        iotdeviceadvisor_api_rate("L-AB741764", "ListTestCases", PUBLISHED_API_RATE),
        // The MQTT connection planes: the CONNECT requests a test device may send per
        // second under one client id, and across the account.
        mqtt_connect_plane("L-A93693EE", "client ID", 1.0),
        iotdeviceadvisor_api_rate("L-ACC4886B", "ListTagsForResource", PUBLISHED_API_RATE),
        mqtt_connect_plane("L-B2C37235", "account", 5.0),
        // The path that STARTS a suite run, which this service publishes at the lower
        // per-second allowance its run-starting path carries.
        iotdeviceadvisor_api_rate("L-D95868BC", "StartSuiteRun", 1.0),
        iotdeviceadvisor_api_rate("L-E1EAD877", "GetSuiteRunReport", PUBLISHED_API_RATE),
        // Six more operations of the per-API rate class, each published under the code a
        // source available here names its operation for: the suite-definition create, the
        // suite-run read, the tag removal, the suite-definition listing, the suite-definition
        // update and the suite-definition delete. The create is published at the lower
        // per-second allowance this service publishes its suite-definition and suite-run WRITE
        // paths at (the sourced `StartSuiteRun` figure) rather than at the class's read
        // allowance; the listing, the update and the delete are published at the class's
        // allowance, which is what that source states for each of the three.
        iotdeviceadvisor_api_rate("L-72BB0AC2", "CreateSuiteDefinition", 1.0),
        iotdeviceadvisor_api_rate("L-78EB42FA", "GetSuiteRun", PUBLISHED_API_RATE),
        iotdeviceadvisor_api_rate("L-A9BBB1E8", "UpdateSuiteDefinition", PUBLISHED_API_RATE),
        iotdeviceadvisor_api_rate("L-C0257F24", "DeleteSuiteDefinition", PUBLISHED_API_RATE),
        iotdeviceadvisor_api_rate("L-D87936C6", "ListSuiteDefinitions", PUBLISHED_API_RATE),
        iotdeviceadvisor_api_rate("L-F1F720AA", "UntagResource", PUBLISHED_API_RATE),
        // The SUITES one account may have running at the same time: a concurrency plane of the
        // account rather than a rate, published under the code and for the plane a source
        // available here states for it. Its own limit and sentence are not among that data, so
        // it carries the concurrency this service publishes a plane of a running suite at
        // ([`CONCURRENT_PLANE_LIMIT`]) and the counted-plane sentence around the plane its own
        // name states, each replaced the moment the row's own fact can be sourced (see the
        // module header of [`super`]).
        quota("Concurrent suites per account", CONCURRENT_PLANE_LIMIT)
            .code("L-3A1E53E8")
            .fixed()
            .describe("The maximum number of concurrent suites per account."),
        // The two planes this service COUNTS rather than rates: the test cases one test suite
        // may hold, and the connections one test endpoint may take. Each is published under
        // the code, at the limit and with the sentence a source available here states for it,
        // as a quota that cannot be raised like every other row of this catalog — the test
        // cases counted in ONE test suite, and the connections counted to an ACCOUNT-SPECIFIC
        // test endpoint.
        quota("Test cases per test suite", 50.0)
            .code("L-5DB0F1ED")
            .fixed()
            .describe("The maximum number of test cases in one test suite."),
        quota("Connections per test endpoint", 5.0)
            .code("L-F9A7549C")
            .fixed()
            .describe(
                "The maximum number of connections to an account-specific test endpoint.",
            ),
    ]
}

/// The resources of ONE of this service's concurrency planes that may be running at once.
///
/// SOURCE: the recorded default-quota listing of this service code, which states this figure
/// for the devices one test suite run may have connected at the same time (`L-814F086E`), so
/// it is the figure this service publishes a concurrency plane of a running suite at rather
/// than one row's own limit.
const CONCURRENT_PLANE_LIMIT: f64 = 1.0;

/// The requests of one operation of this API that may be made per second.
///
/// SOURCE: the recorded default-quota listing of this service code, which publishes this
/// same per-second allowance for every API rate the evidence behind this catalog cites —
/// the tagging path, the test-case listing, the run-report read and the tag listing alike —
/// so it is the figure the CLASS is published at rather than one row's own limit. The one
/// row published at a figure of its own is the path that STARTS a suite run, which states
/// its own.
const PUBLISHED_API_RATE: f64 = 10.0;
