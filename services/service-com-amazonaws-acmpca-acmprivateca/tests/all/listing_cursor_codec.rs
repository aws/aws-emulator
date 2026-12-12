// SPDX-License-Identifier: CC0-1.0

//! The one pagination rule every listing of ONE private CA's items follows, driven over
//! the wire through two of them — `ListTags` and `ListPermissions`.
//!
//! The rule under test: such a listing cuts its page by the one page-size rule the crate
//! holds (the caller's `MaxResults`, else the ceiling the listing publishes) and mints its
//! `NextToken` with the one cursor codec the crate holds, stamped with the listing the page
//! was cut over — so a cursor is resumed by exactly the listing that minted it over exactly
//! the CA it was cut over, and refused everywhere else.
//!
//! The harness — the router, the signed request and the success/refusal helpers — is the
//! one `private_ca_lifecycle` drives the rest of this service with.

use serde_json::{json, Value};
use service_com_amazonaws_acmpca_acmprivateca::state::invalid_next_token_message;

use crate::private_ca_lifecycle::{root_ca_request, string, Emulator};
use crate::resource_policy::error_message;

/// The tag keys every CA this suite builds holds, and therefore the items `ListTags` pages
/// over, in the order it reports them (ascending by key).
const TAG_KEYS: [&str; 3] = ["alpha", "bravo", "charlie"];

/// The source accounts every CA this suite builds is granted to, and therefore the items
/// `ListPermissions` pages over, in the order it reports them (`AccountId`, len 12..12).
const SOURCE_ACCOUNTS: [&str; 3] = ["000000000001", "000000000002", "000000000003"];

/// One paginated read of a single private CA's items, as a test drives it: the operation
/// that mints and resumes its cursors, the output member its page arrives in, the member
/// that identifies one item within the page, and the items a CA this suite builds holds
/// for it.
struct Listing {
    operation: &'static str,
    member: &'static str,
    key_member: &'static str,
    items: &'static [&'static str],
}

/// The two listings this suite drives the shared path through: `ListTags`, and
/// `ListPermissions` as one of the four listings that already called the shared helpers.
const LISTINGS: [Listing; 2] = [
    Listing {
        operation: "ListTags",
        member: "Tags",
        key_member: "Key",
        items: &TAG_KEYS,
    },
    Listing {
        operation: "ListPermissions",
        member: "Permissions",
        key_member: "SourceAccount",
        items: &SOURCE_ACCOUNTS,
    },
];

/// The ceiling a listing of this service that publishes no smaller one of its own cuts a
/// page by, which is also what a request naming no `MaxResults` gets: the maximum the
/// model allows for `MaxResults` (`MaxResults`, `range 1..1000`).
const CEILING: i64 = 1_000;

/// Every `ActionType` member the model declares
/// (`smithy_query(query="shape",shape="ActionType")`); a grant names all of them.
const ACTIONS: [&str; 3] = ["IssueCertificate", "GetCertificate", "ListPermissions"];

/// "At this time, the only valid principal is acm.amazonaws.com"
/// (`CreatePermissionRequest$Principal`).
const PRINCIPAL: &str = "acm.amazonaws.com";

/// A private CA holding [`TAG_KEYS`] as tags and one grant per [`SOURCE_ACCOUNTS`] entry,
/// so both listings have items to page over, and its ARN.
async fn ca_with_items(emulator: &Emulator, case: &str, common_name: &str) -> String {
    let created = emulator
        .ok(
            case,
            "CreateCertificateAuthority",
            &root_ca_request(common_name),
        )
        .await;
    let arn = string(&created, "CertificateAuthorityArn", case);
    emulator
        .ok(
            case,
            "TagCertificateAuthority",
            &json!({
                "CertificateAuthorityArn": arn,
                "Tags": TAG_KEYS
                    .iter()
                    .map(|key| json!({"Key": key, "Value": "paged"}))
                    .collect::<Vec<Value>>(),
            }),
        )
        .await;
    for source_account in SOURCE_ACCOUNTS {
        emulator
            .ok(
                case,
                "CreatePermission",
                &json!({
                    "CertificateAuthorityArn": arn,
                    "Principal": PRINCIPAL,
                    "SourceAccount": source_account,
                    "Actions": ACTIONS,
                }),
            )
            .await;
    }
    arn
}

/// One page of `listing` over `arn`.
async fn page_of(
    emulator: &Emulator,
    case: &str,
    listing: &Listing,
    arn: &str,
    max_results: Option<i64>,
    next_token: Option<&str>,
) -> Value {
    let mut body = json!({"CertificateAuthorityArn": arn});
    if let Some(max) = max_results {
        body["MaxResults"] = json!(max);
    }
    if let Some(token) = next_token {
        body["NextToken"] = json!(token);
    }
    emulator.ok(case, listing.operation, &body).await
}

/// The identifying key of every item on a page, in page order.
fn keys_of(page: &Value, listing: &Listing, case: &str) -> Vec<String> {
    page.get(listing.member)
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected {} to report a {} list, got {page:?}",
                listing.operation, listing.member
            )
        })
        .iter()
        .map(|item| string(item, listing.key_member, case))
        .collect()
}

/// `page["NextToken"]`, as a next page would be asked with it.
fn token_of(page: &Value, case: &str) -> Option<String> {
    page.get("NextToken").map(|token| {
        token
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: NextToken is a string, got {page:?}"))
            .to_string()
    })
}

/// The items `listing` holds, as a page reports them.
fn held(listing: &Listing) -> Vec<String> {
    listing.items.iter().map(|item| (*item).to_string()).collect()
}

/// Both listings cut their pages by the one page-size rule: at most `MaxResults` items per
/// page, every item reported exactly once, and the whole collection in one untruncated
/// page when the caller asks for no page size or for one the collection cannot fill.
///
/// The rows span what the rule generalises over: the listing (so the operation that used
/// to carry its own copy of the rule and one that already called the shared helper are both
/// driven), and the page size — the lower bound of `MaxResults`' `range 1..1000`, sizes
/// that divide and that exactly cover the collection, its upper bound, and no `MaxResults`
/// at all.
#[tokio::test]
async fn both_listings_cut_their_pages_by_the_one_page_size_rule() {
    let emulator = Emulator::new();

    for listing in &LISTINGS {
        let expected = held(listing);
        for max_results in [None, Some(1_i64), Some(2), Some(3), Some(CEILING)] {
            let case = format!("{} with MaxResults={max_results:?}", listing.operation);
            let arn = ca_with_items(
                &emulator,
                &case,
                &format!(
                    "paged-{}-{}",
                    listing.operation,
                    max_results.unwrap_or_default()
                ),
            )
            .await;
            let allowed = max_results.unwrap_or(CEILING) as usize;

            let mut walked: Vec<String> = Vec::new();
            let mut token: Option<String> = None;
            let mut pages = 0_usize;
            loop {
                let page =
                    page_of(&emulator, &case, listing, &arn, max_results, token.as_deref()).await;
                let keys = keys_of(&page, listing, &case);
                pages += 1;
                assert!(
                    !keys.is_empty() && keys.len() <= allowed,
                    "case {case:?}: expected page {pages} to hold 1..={allowed} items, got \
                     {keys:?}"
                );
                walked.extend(keys);
                token = token_of(&page, &case);
                if token.is_none() {
                    break;
                }
                assert!(
                    pages <= expected.len(),
                    "case {case:?}: expected at most {} pages, still paging after {pages}",
                    expected.len()
                );
            }

            assert_eq!(
                walked, expected,
                "case {case:?}: expected the pages to concatenate to {expected:?}, got {walked:?}"
            );
            let wanted_pages = expected.len().div_ceil(allowed);
            assert_eq!(
                pages, wanted_pages,
                "case {case:?}: expected {wanted_pages} page(s), got {pages}"
            );
        }
    }
}

/// A cursor this suite minted: which listing cut it, and over which of the two CAs.
struct Cursor {
    listing: usize,
    certificate_authority: usize,
    token: String,
}

/// A cursor belongs to ONE listing of ONE private CA: the listing that minted it over the
/// CA it was cut over resumes it, and every other listing — the same operation over another
/// CA, and another operation over the very same CA — refuses it with the service's own
/// sentence rather than answering a page cut at a key that came from somewhere else.
///
/// The rows span how a cursor can fail to belong to the listing it is handed to: text that
/// is no cursor at all, text the codec decodes but that stamps no listing, the same
/// listing's cursor over another CA, and the other listing's cursor over the very same CA —
/// each handed to BOTH listings, so the operation that used to carry its own copy of the
/// codec and one that already called the shared codec are judged by one rule.
#[tokio::test]
async fn a_cursor_is_resumed_only_by_the_listing_of_the_ca_that_minted_it() {
    let emulator = Emulator::new();

    let authorities = [
        ca_with_items(&emulator, "the first CA", "cursor-first").await,
        ca_with_items(&emulator, "the second CA", "cursor-second").await,
    ];

    // One cursor per (listing, CA) pair, minted by a page that stopped short of the items
    // the listing had left.
    let mut cursors: Vec<Cursor> = Vec::new();
    for (index, listing) in LISTINGS.iter().enumerate() {
        for (which, arn) in authorities.iter().enumerate() {
            let case = format!("{} over CA {which}", listing.operation);
            let page = page_of(&emulator, &case, listing, arn, Some(1), None).await;
            let keys = keys_of(&page, listing, &case);
            assert_eq!(
                keys.len(),
                1,
                "case {case:?}: a page of one reports one item, got {keys:?}"
            );
            let token = token_of(&page, &case)
                .unwrap_or_else(|| panic!("case {case:?}: a truncated page carries a NextToken"));
            cursors.push(Cursor {
                listing: index,
                certificate_authority: which,
                token,
            });
        }
    }

    // Every refusal and every resumption below is asked of the SECOND CA, so a cursor of
    // the first one is a cursor of another CA.
    const TARGET: usize = 1;
    let target_arn = &authorities[TARGET];

    for (index, listing) in LISTINGS.iter().enumerate() {
        let expected_message = invalid_next_token_message(listing.operation);
        let items = held(listing);

        let mut foreign: Vec<(String, String)> = vec![
            ("text that is not hexadecimal".to_string(), "not-a-cursor".to_string()),
            (
                "hexadecimal text stamping no listing".to_string(),
                hex::encode("alpha"),
            ),
        ];
        for cursor in &cursors {
            if cursor.listing == index && cursor.certificate_authority == TARGET {
                continue;
            }
            let minted_by = LISTINGS[cursor.listing].operation;
            let row = if cursor.listing == index {
                format!("{minted_by}'s own cursor over another CA")
            } else {
                format!("{minted_by}'s cursor over the very same CA")
            };
            foreign.push((row, cursor.token.clone()));
        }

        for (row, token) in &foreign {
            let case = format!("{} handed {row}", listing.operation);
            let answer = emulator
                .refused(
                    &case,
                    listing.operation,
                    &json!({"CertificateAuthorityArn": target_arn, "NextToken": token}),
                    "InvalidNextTokenException",
                )
                .await;
            let message = error_message(&answer, &case);
            assert_eq!(
                message, expected_message,
                "case {case:?}: expected {expected_message:?}, got {message:?}"
            );
            assert!(
                answer.get(listing.member).is_none() && answer.get("NextToken").is_none(),
                "case {case:?}: a refusal reports no page, got {answer:?}"
            );
        }

        // The refusals changed nothing a later caller sees: the listing still reports every
        // item it holds.
        let case = format!("{} after the refusals", listing.operation);
        let whole = page_of(&emulator, &case, listing, target_arn, None, None).await;
        let reported = keys_of(&whole, listing, &case);
        assert_eq!(
            reported, items,
            "case {case:?}: expected the listing to still report {items:?}, got {reported:?}"
        );
        assert!(
            token_of(&whole, &case).is_none(),
            "case {case:?}: a page holding every item carries no NextToken, got {whole:?}"
        );

        // And the listing still resumes on its OWN cursor over this CA: the first page and
        // its continuation are the whole listing.
        let own = cursors
            .iter()
            .find(|cursor| cursor.listing == index && cursor.certificate_authority == TARGET)
            .map(|cursor| cursor.token.clone())
            .expect("each listing minted a cursor over the target CA");
        let case = format!("{} resumed on its own cursor", listing.operation);
        let resumed = page_of(&emulator, &case, listing, target_arn, None, Some(&own)).await;
        let mut walked = vec![items[0].clone()];
        walked.extend(keys_of(&resumed, listing, &case));
        assert_eq!(
            walked, items,
            "case {case:?}: expected the first page and its continuation to be the whole \
             listing {items:?}, got {walked:?}"
        );
    }
}
