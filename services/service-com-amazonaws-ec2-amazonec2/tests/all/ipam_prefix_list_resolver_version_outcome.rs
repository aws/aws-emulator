// SPDX-License-Identifier: CC0-1.0

//! The OUTCOME of the last version an IPAM prefix list resolver created, and the prefix list
//! version a resolver TARGET is to synchronize with — both read back off the delete that
//! echoes the record it deleted. Driven over the wire the service actually speaks: `ec2Query`
//! — an `application/x-www-form-urlencoded` POST whose body carries `Action=<Operation>`,
//! answered with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! The rules under test:
//!
//! * a resolver that has become ACTIVE has taken the first snapshot of what its rules match
//!   ("each version is a snapshot of what CIDRs matched your rules at that moment in time",
//!   `IpamPrefixListResolverVersion`, whose documented example numbers that initial state
//!   version 1), so from then on it reports "the status for the last time a version was
//!   created" (`IpamPrefixListResolver$LastVersionCreationStatus`) and the message naming the
//!   version it created (`$LastVersionCreationStatusMessage`) — on the describe and on the
//!   delete's echo of the record it deleted alike, while a resolver whose creation has not
//!   settled yet has created no version and reports neither;
//! * a target reports "the desired version of the prefix list that this target should
//!   synchronize with" (`IpamPrefixListResolverTarget$DesiredVersion`) whether or not the
//!   create named one: "if not specified, the resolver will target the latest version"
//!   (`CreateIpamPrefixListResolverTargetRequest$DesiredVersion`), which is the version the
//!   list stands at — and the delete echoes the member too.
//!
//! The rows differ along what those generalise over: whether the create pinned a version and
//! which one, which version the prefix list stands at when the target is created, and whether
//! the target tracks the list's latest version. No row is the specification.

use std::time::Duration;

use ec2::state::{
    ADDRESS_FAMILY_IPV4, FIRST_IPAM_PREFIX_LIST_RESOLVER_VERSION, FIRST_PREFIX_LIST_VERSION,
    IPAM_PREFIX_LIST_RESOLVER_STATE_DELETE_IN_PROGRESS,
    IPAM_PREFIX_LIST_RESOLVER_TARGET_STATE_CREATE_COMPLETE,
    IPAM_PREFIX_LIST_RESOLVER_VERSION_CREATION_SUCCESS, IPAM_STATE_CREATE_COMPLETE,
    IPAM_STATE_CREATE_IN_PROGRESS, PREFIX_LIST_ADDRESS_FAMILY_IPV4,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, indexed};
use super::wire::{child, child_text, document, param, Param};

/// The Region every call here is signed for, which is therefore the IPAM's home Region and the
/// Region the prefix lists live in.
const REGION: &str = "us-east-1";

/// How long a wait below may go on for before the test gives up: far above the span the store
/// owes a transition on any host, so a loaded host does not fail a claim about the service.
const GENEROUS_DEADLINE: Duration = Duration::from_secs(60);

/// How often those waits look again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The emulator the tests drive.
fn emulator() -> MultiServiceRouter {
    super::ec2_query::emulator().0
}

/// One `action` call that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = super::ec2_query::call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One element of a body, or a panic naming the case.
fn first(case: &str, body: &str, name: &str) -> String {
    element(body, name).unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

/// One IPAM, through the operation that owns it.
async fn create_ipam(case: &str, router: &MultiServiceRouter) -> String {
    let body = ok(case, router, "CreateIpam", &[]).await;
    first(case, &body, "ipamId")
}

/// One resolver in `ipam_id`, as its id and the body the create answered.
async fn create_resolver(
    case: &str,
    router: &MultiServiceRouter,
    ipam_id: &str,
) -> (String, String) {
    let body = ok(
        case,
        router,
        "CreateIpamPrefixListResolver",
        &[
            param("IpamId", ipam_id),
            param("AddressFamily", ADDRESS_FAMILY_IPV4),
            param("Description", "the resolver whose versions this suite reads"),
        ],
    )
    .await;
    let resolver_id = first(case, &body, "ipamPrefixListResolverId");
    (resolver_id, body)
}

/// One customer-managed prefix list carrying one entry, as its id. A list a create just minted
/// stands at [`FIRST_PREFIX_LIST_VERSION`].
async fn create_prefix_list(case: &str, router: &MultiServiceRouter, name: &str) -> String {
    let body = ok(
        case,
        router,
        "CreateManagedPrefixList",
        &[
            param("PrefixListName", name),
            param("AddressFamily", PREFIX_LIST_ADDRESS_FAMILY_IPV4),
            param("MaxEntries", "5"),
            param("Entry.1.Cidr", "10.0.0.0/24"),
        ],
    )
    .await;
    first(case, &body, "prefixListId")
}

/// The members of one reported resolver this suite asserts on: its state and the outcome of the
/// last version it created.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ReportedResolver {
    state: Option<String>,
    last_version_creation_status: Option<String>,
    last_version_creation_status_message: Option<String>,
}

/// The one reported resolver of a body, read off the element carrying its id so a nested
/// `tagSet` item's members are never mistaken for the resolver's own.
fn read_resolver(case: &str, body: &str) -> ReportedResolver {
    let parsed = document(case, body);
    let node = parsed
        .descendants()
        .find(|node| node.is_element() && child(*node, "ipamPrefixListResolverId").is_some())
        .unwrap_or_else(|| panic!("case {case:?}: no reported resolver in {body}"));
    ReportedResolver {
        state: child_text(node, "state"),
        last_version_creation_status: child_text(node, "lastVersionCreationStatus"),
        last_version_creation_status_message: child_text(
            node,
            "lastVersionCreationStatusMessage",
        ),
    }
}

/// The resolver `resolver_id` names as the describe reports it now.
async fn describe_resolver(
    case: &str,
    router: &MultiServiceRouter,
    resolver_id: &str,
) -> ReportedResolver {
    let body = ok(
        case,
        router,
        "DescribeIpamPrefixListResolvers",
        &indexed("IpamPrefixListResolverId", &[resolver_id]),
    )
    .await;
    read_resolver(case, &body)
}

/// Wait until the resolver reports `wanted`, answering it as the describe then reports it.
///
/// The wait is for that CONDITION — looking again until it holds or [`GENEROUS_DEADLINE`]
/// passes — rather than for a span to go by, so what the test asserts does not depend on how
/// fast this host runs.
async fn until_the_resolver_reports(
    case: &str,
    router: &MultiServiceRouter,
    resolver_id: &str,
    wanted: &str,
) -> ReportedResolver {
    let deadline = std::time::Instant::now() + GENEROUS_DEADLINE;
    loop {
        let reported = describe_resolver(case, router, resolver_id).await;
        if reported.state.as_deref() == Some(wanted) {
            return reported;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the resolver {resolver_id} never reached {wanted}; got {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The status message a version creation that worked carries, as this suite's OWN wording of
/// the sentence AWS answers with rather than one read off the service.
fn created_version_message(version: i64) -> String {
    format!("Successfully created version {version}.")
}

/// The rule: a resolver reports no version creation while it is still being created, and
/// reports the outcome of the first version it created once it is active — on the describe and
/// on the delete's echo alike.
#[tokio::test]
async fn a_resolver_reports_the_outcome_of_the_version_it_created() {
    let case = "the resolver whose versions this suite reads";
    let router = emulator();
    let ipam = create_ipam(case, &router).await;
    let (resolver_id, created) = create_resolver(case, &router, &ipam).await;

    let answered = read_resolver(case, &created);
    assert_eq!(
        answered.state.as_deref(),
        Some(IPAM_STATE_CREATE_IN_PROGRESS),
        "case {case:?}: the create answers the resolver while it is still being created, got \
         {answered:?}"
    );
    assert_eq!(
        (
            answered.last_version_creation_status.as_deref(),
            answered.last_version_creation_status_message.as_deref()
        ),
        (None, None),
        "case {case:?}: a resolver still being created has created no version, got {answered:?}"
    );

    // Once the resolver is active it has taken its first snapshot, so the outcome of that
    // version creation is what every reader of the resolver sees.
    let settled =
        until_the_resolver_reports(case, &router, &resolver_id, IPAM_STATE_CREATE_COMPLETE).await;
    let expected_message = created_version_message(FIRST_IPAM_PREFIX_LIST_RESOLVER_VERSION);
    assert_eq!(
        (
            settled.last_version_creation_status.as_deref(),
            settled.last_version_creation_status_message.as_deref()
        ),
        (
            Some(IPAM_PREFIX_LIST_RESOLVER_VERSION_CREATION_SUCCESS),
            Some(expected_message.as_str())
        ),
        "case {case:?}: expected the outcome of the resolver's first version, got {settled:?}"
    );

    // A read must not change what a later caller sees.
    let again = describe_resolver(case, &router, &resolver_id).await;
    assert_eq!(
        again, settled,
        "case {case:?}: a second read must report the same resolver, got {again:?}"
    );

    // And the delete echoes the record it deleted, that outcome included, so a client that
    // reconciles off the delete's answer reads the same two members.
    let deleted = ok(
        case,
        &router,
        "DeleteIpamPrefixListResolver",
        &[param("IpamPrefixListResolverId", &resolver_id)],
    )
    .await;
    let echoed = read_resolver(case, &deleted);
    assert_eq!(
        echoed,
        ReportedResolver {
            state: Some(IPAM_PREFIX_LIST_RESOLVER_STATE_DELETE_IN_PROGRESS.to_string()),
            last_version_creation_status: Some(
                IPAM_PREFIX_LIST_RESOLVER_VERSION_CREATION_SUCCESS.to_string()
            ),
            last_version_creation_status_message: Some(expected_message),
        },
        "case {case:?}: expected the delete to echo the stored resolver, got {deleted}"
    );
}

/// One row of the target table: whether the create pins a version, how many times the prefix
/// list is revised before the target is created, whether the target tracks the latest version,
/// and the version the target must report as the one it is to synchronize with — `None` meaning
/// "the version the list stands at", which the row reads off the list itself.
struct TargetRow {
    case: &'static str,
    revisions: usize,
    tracking: bool,
    pinned: Option<i64>,
    expected: Option<i64>,
}

/// The rule: a target reports the version it is to synchronize with — the one the create pinned,
/// or the version its prefix list stands at when the create named none — and the delete echoes
/// that member.
#[tokio::test]
async fn a_target_reports_the_prefix_list_version_it_is_to_synchronize_with() {
    let rows: [TargetRow; 5] = [
        TargetRow {
            case: "tracking the latest version of a list at its first version, pinning none",
            revisions: 0,
            tracking: true,
            pinned: None,
            expected: None,
        },
        TargetRow {
            case: "pinning none on a list a revision has moved on",
            revisions: 1,
            tracking: true,
            pinned: None,
            expected: None,
        },
        TargetRow {
            case: "pinning none, not tracking the latest version either",
            revisions: 1,
            tracking: false,
            pinned: None,
            expected: None,
        },
        TargetRow {
            case: "pinned to the first version of a list a revision has moved on",
            revisions: 1,
            tracking: false,
            pinned: Some(FIRST_PREFIX_LIST_VERSION),
            expected: Some(FIRST_PREFIX_LIST_VERSION),
        },
        TargetRow {
            case: "pinned to a version the list does not have",
            revisions: 0,
            tracking: false,
            pinned: Some(FIRST_PREFIX_LIST_VERSION + 40),
            expected: Some(FIRST_PREFIX_LIST_VERSION + 40),
        },
    ];

    let router = emulator();
    let ipam = create_ipam("the IPAM the resolver belongs to", &router).await;
    let (resolver_id, _) = create_resolver("the resolver", &router, &ipam).await;

    for (nth, row) in rows.iter().enumerate() {
        let case = row.case;
        let prefix_list = create_prefix_list(case, &router, &format!("versions-{nth}")).await;
        // A revision can only start from a list that has SETTLED, so each one waits for the
        // version the list then stands at before the next is asked for.
        let mut standing =
            until_the_prefix_list_stands_at(case, &router, &prefix_list, FIRST_PREFIX_LIST_VERSION)
                .await;
        for revision in 0..row.revisions {
            let _ = ok(
                case,
                &router,
                "ModifyManagedPrefixList",
                &[
                    param("PrefixListId", &prefix_list),
                    param(
                        "AddEntry.1.Cidr",
                        &format!("10.0.{}.0/24", revision + 1),
                    ),
                ],
            )
            .await;
            standing =
                until_the_prefix_list_stands_at(case, &router, &prefix_list, standing + 1).await;
        }

        let mut params = vec![
            param("IpamPrefixListResolverId", &resolver_id),
            param("PrefixListId", &prefix_list),
            param("PrefixListRegion", REGION),
            param("TrackLatestVersion", if row.tracking { "true" } else { "false" }),
        ];
        if let Some(pinned) = row.pinned {
            params.push(param("DesiredVersion", &pinned.to_string()));
        }
        let created = ok(
            case,
            &router,
            "CreateIpamPrefixListResolverTarget",
            &params,
        )
        .await;
        let target_id = first(case, &created, "ipamPrefixListResolverTargetId");
        let expected = row.expected.unwrap_or(standing).to_string();
        assert_eq!(
            element(&created, "desiredVersion").as_deref(),
            Some(expected.as_str()),
            "case {case:?}: expected the create to report the version the target is to \
             synchronize with ({expected}), got {created}"
        );

        // The round trip: the describe reports the same member, and so does the delete's echo
        // of the record it deleted.
        let described = ok(
            case,
            &router,
            "DescribeIpamPrefixListResolverTargets",
            &indexed("IpamPrefixListResolverTargetId", &[&target_id]),
        )
        .await;
        assert_eq!(
            element(&described, "desiredVersion").as_deref(),
            Some(expected.as_str()),
            "case {case:?}: expected the describe to report {expected}, got {described}"
        );

        // The delete is asked of a target whose creation has settled, so the row also covers
        // the state a client deletes a live target in.
        let _ = until_the_target_reports(
            case,
            &router,
            &target_id,
            IPAM_PREFIX_LIST_RESOLVER_TARGET_STATE_CREATE_COMPLETE,
        )
        .await;
        let deleted = ok(
            case,
            &router,
            "DeleteIpamPrefixListResolverTarget",
            &[param("IpamPrefixListResolverTargetId", &target_id)],
        )
        .await;
        assert_eq!(
            element(&deleted, "desiredVersion").as_deref(),
            Some(expected.as_str()),
            "case {case:?}: expected the delete to echo {expected}, got {deleted}"
        );
    }
}

/// The version `DescribeManagedPrefixLists` reports for `prefix_list_id`, once the list has
/// SETTLED at `version` or above. A CONDITION wait, for the reason
/// [`until_the_resolver_reports`] is one.
async fn until_the_prefix_list_stands_at(
    case: &str,
    router: &MultiServiceRouter,
    prefix_list_id: &str,
    version: i64,
) -> i64 {
    let deadline = std::time::Instant::now() + GENEROUS_DEADLINE;
    loop {
        let body = ok(
            case,
            router,
            "DescribeManagedPrefixLists",
            &indexed("PrefixListId", &[prefix_list_id]),
        )
        .await;
        let state = first(case, &body, "state");
        let standing: i64 = first(case, &body, "version")
            .parse()
            .unwrap_or_else(|_| panic!("case {case:?}: the version must be a number: {body}"));
        if state.ends_with("-complete") && standing >= version {
            return standing;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the prefix list {prefix_list_id} never settled at version {version} \
             or above; it is {state:?} at version {standing}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The state `DescribeIpamPrefixListResolverTargets` reports for `target_id`, waited for by
/// looking again rather than by sleeping a span.
async fn until_the_target_reports(
    case: &str,
    router: &MultiServiceRouter,
    target_id: &str,
    wanted: &str,
) -> String {
    let deadline = std::time::Instant::now() + GENEROUS_DEADLINE;
    loop {
        let body = ok(
            case,
            router,
            "DescribeIpamPrefixListResolverTargets",
            &indexed("IpamPrefixListResolverTargetId", &[target_id]),
        )
        .await;
        let parsed = document(case, &body);
        let node = parsed
            .descendants()
            .find(|node| {
                node.is_element() && child(*node, "ipamPrefixListResolverTargetId").is_some()
            })
            .unwrap_or_else(|| panic!("case {case:?}: no reported target in {body}"));
        let state = child_text(node, "state").unwrap_or_default();
        if state == wanted {
            return state;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the target {target_id} never reached {wanted}; it is {state:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
