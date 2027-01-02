// SPDX-License-Identifier: CC0-1.0

//! What `ModifyManagedPrefixList` does with an entry the list ALREADY carries, and how it words
//! the three refusals a revision of the entry set can earn — driven over the wire the service
//! actually speaks: `ec2Query` — an `application/x-www-form-urlencoded` POST whose body carries
//! `Action=…`, answered with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! The rules under test:
//!
//! 1. "One or more entries to add to the prefix list" (`$AddEntries`), and an entry IS "a CIDR
//!    block and an optional description" (`AddPrefixListEntry`): an addition naming a block the
//!    list already carries REPLACES that entry — which is how a caller re-describes an entry —
//!    rather than being refused or stored twice, and the list still holds one entry per block
//!    afterwards. Like every other revision of the entry set it creates a NEW VERSION
//!    ("adding or removing entries in a prefix list creates a new version of the prefix list").
//! 2. A block whose IP version is not the list's declared `AddressFamily` is one PARAMETER
//!    carrying a value that list cannot take: `InvalidParameterValue`, naming the block and the
//!    family the list can hold.
//! 3. A `RemoveEntries` block the list carries no entry for is a conflict between the
//!    MODIFICATION and the list it is of, which is the prefix list's own error class:
//!    `InvalidPrefixListModification`, naming the block.
//! 4. "You cannot modify the entries of a prefix list and modify the size of a prefix list at
//!    the same time" (`$MaxEntries`): `InvalidParameterCombination`, naming the parameters that
//!    cannot be modified together.
//!
//! The rows span what each rule generalises over: which member names the block (the additions
//! and the removals), both address families, whether the entry being replaced carried a
//! description at all, and which of the two entry members is combined with `MaxEntries`. The
//! codes and sentences are spelled out here as literals rather than read from the service's own
//! constants: a suite importing those would pass by agreeing with itself.

use std::time::Duration;

use ec2::state::{PREFIX_LIST_ADDRESS_FAMILY_IPV4, PREFIX_LIST_ADDRESS_FAMILY_IPV6};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, error_message};

/// The Region every call of this suite is signed for.
const REGION: &str = "us-west-2";

/// The state a list's creation settles into, and the one a revision settles into — the words of
/// the modelled `PrefixListState` catalog
/// (`smithy_query(query="shape",shape="PrefixListState")`) this suite waits on.
const CREATE_COMPLETE: &str = "create-complete";
const MODIFY_COMPLETE: &str = "modify-complete";

/// How long a poll loop keeps looking for a clock-owed move before it gives up: generous, so a
/// loaded host is never the reason a case fails.
const POLL_DEADLINE: Duration = Duration::from_secs(120);

/// How long it waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// One form field.
fn param(name: &str, value: &str) -> (String, String) {
    (name.to_string(), value.to_string())
}

/// One row of the refusal table: the case, the list it revises, the fields it sends, and the
/// code and the whole sentence it must be refused with.
type RefusalRow<'r> = (&'static str, &'r str, Vec<(String, String)>, &'static str, String);

/// One call that must be served, as its body.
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

/// One prefix list of `family` holding `entries`, settled into the state a revision is admitted
/// from; answers its id.
async fn settled_list(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    family: &str,
    max_entries: usize,
    entries: &[(&str, Option<&str>)],
) -> String {
    let mut params = vec![
        param("PrefixListName", name),
        param("AddressFamily", family),
        param("MaxEntries", &max_entries.to_string()),
    ];
    for (index, (cidr, description)) in entries.iter().enumerate() {
        params.push(param(&format!("Entry.{}.Cidr", index + 1), cidr));
        if let Some(description) = description {
            params.push(param(
                &format!("Entry.{}.Description", index + 1),
                description,
            ));
        }
    }
    let body = ok(router, case, "CreateManagedPrefixList", &params).await;
    let prefix_list_id = element(&body, "prefixListId")
        .unwrap_or_else(|| panic!("case {case:?}: the create must mint a list: {body}"));
    let state = poll_until_state(router, case, &prefix_list_id, CREATE_COMPLETE).await;
    assert_eq!(
        state, CREATE_COMPLETE,
        "case {case:?}: the list must settle before it is revised, got {state:?}"
    );
    prefix_list_id
}

/// The state `DescribeManagedPrefixLists` reports for `prefix_list_id` once it is `wanted`: the
/// state is looked at AGAIN in a loop until it has moved or a generous deadline passes, so the
/// wait is for the CONDITION rather than for a span of the clock.
async fn poll_until_state(
    router: &MultiServiceRouter,
    case: &str,
    prefix_list_id: &str,
    wanted: &str,
) -> String {
    let deadline = std::time::Instant::now() + POLL_DEADLINE;
    loop {
        let body = ok(
            router,
            case,
            "DescribeManagedPrefixLists",
            &[param("PrefixListId.1", prefix_list_id)],
        )
        .await;
        let state = element(&body, "state").unwrap_or_default();
        if state == wanted || std::time::Instant::now() >= deadline {
            break state;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The entries the list `prefix_list_id` reports, as `(cidr, description)`.
async fn entries_of(
    router: &MultiServiceRouter,
    case: &str,
    prefix_list_id: &str,
) -> Vec<(String, Option<String>)> {
    let body = ok(
        router,
        case,
        "GetManagedPrefixListEntries",
        &[param("PrefixListId", prefix_list_id)],
    )
    .await;
    let document = super::wire::document(case, &body);
    super::wire::set_items(document.root_element(), "entrySet")
        .into_iter()
        .map(|item| {
            (
                super::wire::child_text(item, "cidr").unwrap_or_default(),
                super::wire::child_text(item, "description"),
            )
        })
        .collect()
}

/// The version the list `prefix_list_id` stands at.
async fn version_of(router: &MultiServiceRouter, case: &str, prefix_list_id: &str) -> i64 {
    let body = ok(
        router,
        case,
        "DescribeManagedPrefixLists",
        &[param("PrefixListId.1", prefix_list_id)],
    )
    .await;
    element(&body, "version")
        .and_then(|version| version.parse().ok())
        .unwrap_or_else(|| panic!("case {case:?}: the list must report its version: {body}"))
}

/// RULE 1: an addition naming a block the list already carries replaces that entry and moves
/// the list to a new version, in both address families and whether or not the entry it replaces
/// carried a description.
#[tokio::test]
async fn an_addition_of_a_held_block_replaces_that_entry() {
    let (router, _engine) = super::ec2_query::emulator();

    /// One row: the family, the block the list holds and what it was described as, and the
    /// description the addition replaces it with.
    struct Row {
        case: &'static str,
        name: &'static str,
        family: &'static str,
        held: &'static str,
        described_as: Option<&'static str>,
        replaced_with: Option<&'static str>,
    }
    let rows = [
        Row {
            case: "an IPv4 entry re-described",
            name: "replace-ipv4",
            family: PREFIX_LIST_ADDRESS_FAMILY_IPV4,
            held: "100.71.20.0/24",
            described_as: Some("as created"),
            replaced_with: Some("as revised"),
        },
        Row {
            case: "an IPv4 entry that carried no description, now given one",
            name: "replace-ipv4-undescribed",
            family: PREFIX_LIST_ADDRESS_FAMILY_IPV4,
            held: "10.30.0.0/16",
            described_as: None,
            replaced_with: Some("described at last"),
        },
        Row {
            case: "an IPv6 entry re-described",
            name: "replace-ipv6",
            family: PREFIX_LIST_ADDRESS_FAMILY_IPV6,
            held: "2001:db8:70::/48",
            described_as: Some("as created"),
            replaced_with: Some("as revised"),
        },
    ];

    for row in rows {
        let Row {
            case,
            name,
            family,
            held,
            described_as,
            replaced_with,
        } = row;
        // The list holds the block already, beside a second entry so the revision cannot be
        // read as replacing the whole set.
        let other = if family == PREFIX_LIST_ADDRESS_FAMILY_IPV6 {
            "2001:db8:71::/48"
        } else {
            "192.0.2.0/24"
        };
        let prefix_list_id = settled_list(
            &router,
            case,
            name,
            family,
            3,
            &[(held, described_as), (other, Some("untouched"))],
        )
        .await;
        let before = version_of(&router, case, &prefix_list_id).await;

        let mut params = vec![
            param("PrefixListId", &prefix_list_id),
            param("AddEntry.1.Cidr", held),
        ];
        if let Some(description) = replaced_with {
            params.push(param("AddEntry.1.Description", description));
        }
        ok(&router, case, "ModifyManagedPrefixList", &params).await;
        let state = poll_until_state(&router, case, &prefix_list_id, MODIFY_COMPLETE).await;
        assert_eq!(
            state, MODIFY_COMPLETE,
            "case {case:?}: the revision must settle, got {state:?}"
        );

        // One entry per block, with the description the addition named, and the other entry
        // left as it was.
        let mut reported = entries_of(&router, case, &prefix_list_id).await;
        reported.sort_by(|left, right| left.0.cmp(&right.0));
        let mut expected = vec![
            (
                held.to_string(),
                replaced_with.map(std::string::ToString::to_string),
            ),
            (other.to_string(), Some("untouched".to_string())),
        ];
        expected.sort_by(|left, right| left.0.cmp(&right.0));
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the replaced entry beside the untouched one, got \
             {reported:?}"
        );
        // And the revision created a version, as every revision of the entry set does.
        let after = version_of(&router, case, &prefix_list_id).await;
        assert_eq!(
            after,
            before + 1,
            "case {case:?}: the revision must move the list to the next version, got {after}"
        );
    }
}

/// RULES 2, 3 and 4: the three refusals a revision of the entry set earns, each with the code
/// and the whole sentence EC2 states for its class — and the list is left as it was.
#[tokio::test]
async fn a_revision_the_list_cannot_take_is_refused_in_its_own_class() {
    let (router, _engine) = super::ec2_query::emulator();
    let ipv4 = settled_list(
        &router,
        "the IPv4 list",
        "refusal-ipv4",
        PREFIX_LIST_ADDRESS_FAMILY_IPV4,
        3,
        &[("100.71.20.0/24", Some("held"))],
    )
    .await;
    let ipv6 = settled_list(
        &router,
        "the IPv6 list",
        "refusal-ipv6",
        PREFIX_LIST_ADDRESS_FAMILY_IPV6,
        3,
        &[("2001:db8:70::/48", Some("held"))],
    )
    .await;

    // (case, the list, the fields, the code, the whole sentence)
    let rows: Vec<RefusalRow<'_>> = vec![
        (
            "an IPv6 block added to an IPv4 list",
            ipv4.as_str(),
            vec![param("AddEntry.1.Cidr", "2001:db8:70::/48")],
            "InvalidParameterValue",
            "An (IPv4) prefix list cannot contain an (2001:db8:70::/48) CIDR.".to_string(),
        ),
        (
            "an IPv4 block added to an IPv6 list",
            ipv6.as_str(),
            vec![param("AddEntry.1.Cidr", "100.71.20.0/24")],
            "InvalidParameterValue",
            "An (IPv6) prefix list cannot contain an (100.71.20.0/24) CIDR.".to_string(),
        ),
        (
            "an IPv6 block REMOVED from an IPv4 list, so the family rule holds for both members",
            ipv4.as_str(),
            vec![param("RemoveEntry.1.Cidr", "2001:db8:70::/48")],
            "InvalidParameterValue",
            "An (IPv4) prefix list cannot contain an (2001:db8:70::/48) CIDR.".to_string(),
        ),
        (
            "a removal of a block the list never held",
            ipv4.as_str(),
            vec![param("RemoveEntry.1.Cidr", "100.66.6.0/24")],
            "InvalidPrefixListModification",
            "The specified entry with the CIDR (100.66.6.0/24) does not exist.".to_string(),
        ),
        (
            "a removal of another block the list never held, in the other family",
            ipv6.as_str(),
            vec![param("RemoveEntry.1.Cidr", "2001:db8:99::/48")],
            "InvalidPrefixListModification",
            "The specified entry with the CIDR (2001:db8:99::/48) does not exist.".to_string(),
        ),
        (
            "a resize asked for together with an addition",
            ipv4.as_str(),
            vec![
                param("MaxEntries", "5"),
                param("AddEntry.1.Cidr", "10.40.0.0/16"),
            ],
            "InvalidParameterCombination",
            "You cannot modify these parameters together in the same request: \
             AddEntries/RemoveEntries, MaxEntries"
                .to_string(),
        ),
        (
            "a resize asked for together with a removal",
            ipv4.as_str(),
            vec![
                param("MaxEntries", "5"),
                param("RemoveEntry.1.Cidr", "100.71.20.0/24"),
            ],
            "InvalidParameterCombination",
            "You cannot modify these parameters together in the same request: \
             AddEntries/RemoveEntries, MaxEntries"
                .to_string(),
        ),
    ];

    for (case, prefix_list_id, fields, code, message) in rows {
        let before = entries_of(&router, case, prefix_list_id).await;
        let mut params = vec![param("PrefixListId", prefix_list_id)];
        params.extend(fields);
        let (status, body) = call(&router, REGION, "ModifyManagedPrefixList", &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            code,
            "case {case:?}: expected the code {code}, got {body}"
        );
        assert_eq!(
            error_message(&body),
            message,
            "case {case:?}: expected the whole sentence, got {:?}",
            error_message(&body)
        );
        assert_eq!(
            entries_of(&router, case, prefix_list_id).await,
            before,
            "case {case:?}: a refused revision must leave the entry set as it was"
        );
    }
}
