// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `nextToken` of this service's three paginated LISTINGS
//! (`ListScopes`, `ListMonitors`, `ListPerformanceMonitors`), driven over the
//! service's own `restJson1` wire protocol through the one harness this crate
//! shares.
//!
//! The rule under test: a listing's `nextToken` is the service's own cursor, so only
//! a token a page of THAT listing issued resumes its walk, and every other token —
//! malformed, truncated, altered, another listing's, or one composed to carry the
//! cursor's internal shape around a position no page ever stopped at — is refused
//! with the modelled `ValidationException` (HTTP 400) instead of being served as a
//! page. Each test asserts that over a SET of inputs: the three listings, and the
//! shape of the token handed back.

use serde_json::json;

use crate::harness::{extra_region, targets, Answer, Emulator};

/// The sentence every listing of this service refuses an unissued cursor with
/// (`state::invalid_next_token`).
const REFUSAL: &str = "NextToken provided isn't valid.";

/// The paginated listings this rule covers, each with the cursor tag it mints
/// (`state::SCOPES_PAGE_TAG`, `state::MONITORS_PAGE_TAG`,
/// `state::PERFORMANCE_MONITORS_PAGE_TAG`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Listing {
    Scopes,
    Monitors,
    PerformanceMonitors,
}

/// Every listing the rule covers.
const LISTINGS: [Listing; 3] = [
    Listing::Scopes,
    Listing::Monitors,
    Listing::PerformanceMonitors,
];

impl Listing {
    fn tag(self) -> &'static str {
        match self {
            Listing::Scopes => "scopes/1:",
            Listing::Monitors => "monitors/1:",
            Listing::PerformanceMonitors => "performance-monitors/1:",
        }
    }

    /// The list member the summaries arrive in, from each operation's output shape.
    fn member(self) -> &'static str {
        match self {
            Listing::Scopes => "scopes",
            Listing::Monitors | Listing::PerformanceMonitors => "monitors",
        }
    }

    /// The member of a summary that carries the record's key — the store orders each
    /// listing by it, so it is also what a cursor names.
    fn key_member(self) -> &'static str {
        match self {
            Listing::Scopes => "scopeId",
            Listing::Monitors | Listing::PerformanceMonitors => "monitorName",
        }
    }

    async fn list(self, emulator: &Emulator, query: &str) -> Answer {
        match self {
            Listing::Scopes => emulator.list_scopes(query).await,
            Listing::Monitors => emulator.list_monitors(query).await,
            Listing::PerformanceMonitors => emulator.list_performance_monitors(query).await,
        }
    }

    async fn delete(self, emulator: &Emulator, key: &str) -> Answer {
        match self {
            Listing::Scopes => emulator.delete_scope(key).await,
            Listing::Monitors => emulator.delete_monitor(key).await,
            Listing::PerformanceMonitors => emulator.delete_performance_monitor(key).await,
        }
    }

    /// Create `count` records of this listing's resource, and answer their keys in
    /// the order the listing walks them.
    async fn populate(self, emulator: &Emulator, count: usize) -> Vec<String> {
        let mut keys = Vec::new();
        for index in 0..count {
            let answer = match self {
                // The account holds one scope per Region (`state::SCOPE_QUOTA`), so
                // each scope is created in its own Region.
                Listing::Scopes => {
                    let region = extra_region(index);
                    let account = format!("{:012}", 100_000_000_000u64 + index as u64);
                    emulator
                        .create_scope_in(
                            region,
                            json!({ "targets": targets(&[(account.as_str(), region)]) }),
                        )
                        .await
                }
                Listing::Monitors => {
                    let scope_arn = emulator.scope_for_monitors().await;
                    emulator
                        .create_monitor(json!({
                            "monitorName": format!("cursor-monitor-{index}"),
                            "scopeArn": scope_arn,
                            "localResources": [{
                                "type": "AWS::EC2::VPC",
                                "identifier": format!("vpc-{index:017x}"),
                            }],
                        }))
                        .await
                }
                Listing::PerformanceMonitors => {
                    emulator
                        .create_performance_monitor(json!({
                            "monitorName": format!("cursor-performance-{index}"),
                            "targets": [{
                                "type": "AWS::EC2::VPC",
                                "identifier": format!(
                                    "arn:aws:ec2:us-west-2:123456789012:vpc/vpc-{index:017x}"
                                ),
                            }],
                        }))
                        .await
                }
            };
            assert!(
                answer.status == 200 || answer.status == 201,
                "case {self:?} record #{index}: the record must be created, got {} with body {}",
                answer.status,
                answer.body
            );
            keys.push(answer.text(self.key_member()));
        }
        keys.sort();
        keys
    }
}

/// The keys one page reports, in page order.
fn keys(listing: Listing, answer: &Answer) -> Vec<String> {
    answer
        .member(listing.member())
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| {
            item.get(listing.key_member())
                .and_then(|value| value.as_str())
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// One page of `listing`, asked for with `max_results` and `token`.
async fn page(
    emulator: &Emulator,
    listing: Listing,
    max_results: i32,
    token: Option<&str>,
) -> Answer {
    let mut query = format!("?maxResults={max_results}");
    if let Some(cursor) = token {
        query.push_str(&format!("&nextToken={cursor}"));
    }
    listing.list(emulator, &query).await
}

/// The cursor a page carried onward, or `None` on the last page.
fn issued(answer: &Answer) -> Option<String> {
    answer
        .member("nextToken")
        .as_str()
        .filter(|token| !token.is_empty())
        .map(ToString::to_string)
}

/// A token built out of an ISSUED one: the authenticator the issued token carries
/// ahead of its position is kept verbatim, and the position behind it is replaced by
/// `tag` and `key`.
///
/// That is the forgery a client can actually build, since a cursor travels in the
/// clear behind its authenticator (`service_common::page_tokens`): it reuses the
/// bytes the listing itself put in front of the position rather than guessing them, so
/// a token refused here is refused for the POSITION it names and not for its shape.
fn repositioned(issued: &str, tag: &str, key: &str) -> String {
    let raw = ::hex::decode(issued).expect("an issued cursor is hex");
    let (authenticator, _) = raw.split_at(::service_common::page_tokens::AUTHENTICATOR_BYTES);
    ::hex::encode([authenticator, format!("{tag}{key}").as_bytes()].concat())
}

/// Assert `answer` is the modelled refusal of a `nextToken` the listing never issued.
fn assert_refused(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 400,
        "case {case}: expected 400, got {} with body {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.class(),
        "ValidationException",
        "case {case}: expected ValidationException, got {:?} with body {}",
        answer.class(),
        answer.body
    );
    assert_eq!(
        answer.sentence(),
        REFUSAL,
        "case {case}: expected {REFUSAL:?}, got {:?}",
        answer.sentence()
    );
}

#[tokio::test]
async fn an_issued_cursor_walks_every_listing_exactly_once() {
    for listing in LISTINGS {
        let emulator = Emulator::new();
        let expected = listing.populate(&emulator, 3).await;

        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0usize;
        loop {
            let answer = page(&emulator, listing, 1, token.as_deref()).await;
            assert_eq!(
                answer.status, 200,
                "case {listing:?} page {pages}: an issued cursor is accepted, got {} with body {}",
                answer.status, answer.body
            );
            walked.extend(keys(listing, &answer));
            pages += 1;
            assert!(
                pages <= expected.len() + 1,
                "case {listing:?}: paging did not terminate after {pages} pages"
            );
            token = issued(&answer);
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            walked, expected,
            "case {listing:?}: expected every record exactly once in key order, got {walked:?}"
        );
    }
}

#[tokio::test]
async fn a_cursor_no_page_issued_is_refused_by_every_listing() {
    for listing in LISTINGS {
        let emulator = Emulator::new();
        let stored = listing.populate(&emulator, 3).await;
        let tag = listing.tag();

        // One page's worth, so the listing issues a cursor of its own to build the
        // forgeries out of.
        let first = page(&emulator, listing, 1, None).await;
        let cursor = issued(&first).unwrap_or_else(|| {
            panic!(
                "case {listing:?}: the first of three records must carry a nextToken, got body {}",
                first.body
            )
        });

        // Every row is a token no page of this listing handed out. They differ along
        // what a client can get wrong or make up: the token's encoding, its
        // position's key — invented, sorting before or after the whole store, or a
        // stored key the walk never stopped at — and the bytes of an issued cursor.
        let rows = [
            ("not hex at all", "not-a-token".to_string()),
            ("an odd-length hex string", "abc".to_string()),
            (
                "this listing's tag and an invented key, with nothing ahead of it",
                ::hex::encode(format!("{tag}zzzzzz")),
            ),
            (
                "this listing's tag and a stored key, with nothing ahead of it",
                ::hex::encode(format!("{tag}{}", stored[1])),
            ),
            (
                "an issued cursor repositioned at an invented key past every record",
                repositioned(&cursor, tag, "zzzzzz"),
            ),
            (
                "an issued cursor repositioned at an invented key before every record",
                repositioned(&cursor, tag, "000000"),
            ),
            (
                "an issued cursor repositioned at the first record, which no page stopped at",
                repositioned(&cursor, tag, &stored[0]),
            ),
            (
                "an issued cursor repositioned at the last record",
                repositioned(&cursor, tag, &stored[2]),
            ),
            (
                "an issued cursor with its last byte dropped",
                cursor[..cursor.len() - 2].to_string(),
            ),
            (
                "an issued cursor with one hex digit changed",
                altered(&cursor),
            ),
            (
                "an issued cursor re-spelled in upper-case hex",
                cursor.to_uppercase(),
            ),
        ];

        for (row, token) in rows {
            // An upper-case re-spelling of a token whose hex carries no letters is
            // that same token, which is no forgery.
            if token == cursor {
                continue;
            }
            let case = format!("{listing:?}: {row} ({token:?})");
            let answer = page(&emulator, listing, 1, Some(&token)).await;
            assert_refused(&case, &answer);
        }

        // The refusals changed nothing: the listing still walks the whole store.
        let answer = page(&emulator, listing, 25, None).await;
        assert_eq!(
            keys(listing, &answer),
            stored,
            "case {listing:?}: every record is still listed after the refusals, got {:?}",
            keys(listing, &answer)
        );
    }
}

/// An issued cursor with its first hex digit changed, so it still decodes as hex and
/// still names the same position while the token itself is not the one issued.
fn altered(cursor: &str) -> String {
    let mut digits: Vec<char> = cursor.chars().collect();
    digits[0] = if digits[0] == '0' { '1' } else { '0' };
    digits.into_iter().collect()
}

#[tokio::test]
async fn a_cursor_of_one_listing_resumes_no_other_listing() {
    let emulator = Emulator::new();
    for listing in LISTINGS {
        listing.populate(&emulator, 3).await;
    }

    for issuer in LISTINGS {
        let first = page(&emulator, issuer, 1, None).await;
        let cursor = issued(&first).unwrap_or_else(|| {
            panic!(
                "case {issuer:?}: the first of three records must carry a nextToken, got body {}",
                first.body
            )
        });
        for taker in LISTINGS {
            if taker == issuer {
                continue;
            }
            let rows = [
                ("the cursor as issued", cursor.clone()),
                (
                    "the cursor re-tagged for this listing",
                    repositioned(&cursor, taker.tag(), "0"),
                ),
            ];
            for (row, token) in rows {
                let case = format!("{taker:?} handed {issuer:?}'s cursor: {row} ({token:?})");
                let answer = page(&emulator, taker, 1, Some(&token)).await;
                assert_refused(&case, &answer);
            }
        }
    }
}

#[tokio::test]
async fn an_issued_cursor_resumes_after_the_record_it_stopped_at_is_deleted() {
    // The cursor is a lower bound on the walk's key order, not a lookup, so a
    // listing resumes from a token it issued even once that record is gone — the
    // walk continues at the next key instead of refusing the client's own token.
    for listing in LISTINGS {
        let emulator = Emulator::new();
        let stored = listing.populate(&emulator, 3).await;

        let first = page(&emulator, listing, 1, None).await;
        let cursor = issued(&first).unwrap_or_else(|| {
            panic!(
                "case {listing:?}: the first of three records must carry a nextToken, got body {}",
                first.body
            )
        });

        // Each delete answers the success status its own `@http` trait names (200
        // for a scope and a monitor, 204 for a performance monitor).
        let deleted = listing.delete(&emulator, &stored[1]).await;
        assert!(
            matches!(deleted.status, 200 | 204),
            "case {listing:?}: the record the cursor stopped at must be deletable, got {} with body {}",
            deleted.status,
            deleted.body
        );

        let resumed = page(&emulator, listing, 25, Some(&cursor)).await;
        assert_eq!(
            resumed.status, 200,
            "case {listing:?}: the issued cursor is still accepted, got {} with body {}",
            resumed.status, resumed.body
        );
        assert_eq!(
            keys(listing, &resumed),
            vec![stored[2].clone()],
            "case {listing:?}: expected the walk to continue at {:?}, got {:?}",
            stored[2],
            keys(listing, &resumed)
        );
    }
}
