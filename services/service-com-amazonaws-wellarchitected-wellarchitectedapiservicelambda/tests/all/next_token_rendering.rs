// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for ONE rule about the FORM of the `NextToken` a paginated read of
//! this service hands back: the service RENDERS every continuation token the one way, and
//! that rendering is a canonical base64 one inside the member's own character class.
//!
//! `NextToken` is "The token to use to retrieve the next set of results", and the only thing
//! the model states about its value is `@pattern(^[A-Za-z0-9+\/=_-]+$)`
//! (`smithy_query(query="shape", shape="NextToken")`): no length, no alphabet, no internal
//! syntax, because a client does not read a token — it hands the value back as it was given.
//! The bytes of one are therefore the server's own, and differ from one service instance to
//! the next. What does NOT differ, and is what this suite pins:
//!
//! 1. Every character of an issued token is inside the modelled class, so the value a client
//!    stores, logs, re-encodes or validates against that pattern is the value it was handed.
//! 2. ONE rendering, for every paginated read of the service: the token is the CANONICAL
//!    base64 rendering of the bytes it carries — decoding it and rendering those bytes again
//!    reproduces the token exactly, padding included — and one alphabet renders the tokens of
//!    every read, so no read spells its cursor in a second alphabet, unpadded, or in some
//!    other coding of its own. A client that keeps tokens from two of this service's reads in
//!    one column sees one character class.
//! 3. The token is a FUNCTION of the position: the same page asked for twice hands back the
//!    same token, so one position in one enumeration is one value.
//! 4. The token RESUMES, exactly as it was handed out: the page it fetches is the page after
//!    the one that issued it.
//!
//! The rows differ along what the rule generalises over: WHICH paginated read issued the
//! token — five of them, so five kinds of cursor (a `QuestionId` of a lens review, a lens
//! catalog key, a `WorkloadId`, a `ProfileArn` and a `MilestoneNumber`, the last of them a
//! number rather than a string) — and the wire form each binds its paging members to (three
//! bind them to the query string, two carry them in the request body).
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do in
//! production. The HTTP client and the resource builders are the shared
//! `super::workload_harness`.

use base64::engine::general_purpose::{STANDARD, URL_SAFE};
use base64::Engine as _;
use serde_json::{json, Value};

use super::workload_harness::{
    created_id, created_profile, encode_path_segment, minimal_create, Answer, Client,
};

/// The page size every read under test is driven at when a token has to be forced out: one
/// item a page, so a collection holding more than one item leaves items behind the page.
const ONE_PER_PAGE: usize = 1;

/// How many items each collection under test holds at least, so a page of
/// [`ONE_PER_PAGE`] leaves something behind it and the resumed page has an item to report.
const ITEM_COUNT: usize = 2;

/// A page large enough to carry every item of each collection under test at once, so the
/// resumed page can be checked against what the whole collection reports.
const WHOLE_PAGE: usize = 50;

/// The framework lens the answers read under test is taken against — the lens a workload
/// reviews by default — and the pillar that read is narrowed to, so one page of
/// [`WHOLE_PAGE`] holds the whole selection (the lens asks more questions than that).
const FRAMEWORK_LENS: &str = "wellarchitected";
const FRAMEWORK_PILLAR: &str = "costOptimization";

/// One paginated read under test, with whatever its pages are listed from.
enum Read {
    Answers(String),
    Lenses,
    Workloads,
    Profiles,
    Milestones(String),
}

impl Read {
    /// The list member the read reports its page in.
    fn page_member(&self) -> &'static str {
        match self {
            Read::Answers(_) => "AnswerSummaries",
            Read::Lenses => "LensSummaries",
            Read::Workloads => "WorkloadSummaries",
            Read::Profiles => "ProfileSummaries",
            Read::Milestones(_) => "MilestoneSummaries",
        }
    }

    /// The member that identifies one reported item, which is also what the read orders and
    /// resumes its pages by — the cursor the token stands for.
    fn id_member(&self) -> &'static str {
        match self {
            Read::Answers(_) => "QuestionId",
            Read::Lenses => "LensAlias",
            Read::Workloads => "WorkloadId",
            Read::Profiles => "ProfileArn",
            Read::Milestones(_) => "MilestoneNumber",
        }
    }

    /// The read itself, at `page_size` items a page and resuming from `token` when one is
    /// given. Each operation's own wire form: the three `GET` reads bind their paging
    /// members to the query string, the two `POST` reads carry them in the request body.
    ///
    /// A token bound to the query string is percent-encoded, the way a client encodes any
    /// query value, so the rule under test is about the token's rendering and not about
    /// which of its characters happen to need escaping on the way back.
    async fn list(&self, client: &Client, page_size: usize, token: Option<&str>) -> Answer {
        let query = match token {
            Some(token) => format!(
                "MaxResults={page_size}&NextToken={}",
                encode_path_segment(token)
            ),
            None => format!("MaxResults={page_size}"),
        };
        let mut body = json!({ "MaxResults": page_size });
        if let Some(token) = token {
            body["NextToken"] = json!(token);
        }
        match self {
            Read::Answers(workload_id) => {
                client
                    .send(
                        "GET",
                        &format!(
                            "/workloads/{}/lensReviews/{FRAMEWORK_LENS}/answers\
                             ?PillarId={FRAMEWORK_PILLAR}&{query}",
                            encode_path_segment(workload_id)
                        ),
                        None,
                    )
                    .await
            }
            Read::Lenses => client.send("GET", &format!("/lenses?{query}"), None).await,
            Read::Workloads => client.list(body).await,
            Read::Profiles => client.list_profiles(&query).await,
            Read::Milestones(workload_id) => {
                client
                    .send(
                        "POST",
                        &format!(
                            "/workloads/{}/milestonesSummaries",
                            encode_path_segment(workload_id)
                        ),
                        Some(body),
                    )
                    .await
            }
        }
    }
}

/// One page: the ids it reported, in order, and the `NextToken` it answered with.
async fn page_of(
    client: &Client,
    read: &Read,
    page_size: usize,
    token: Option<&str>,
    case: &str,
) -> (Vec<String>, Option<String>) {
    let answer = read.list(client, page_size, token).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected HTTP 200, got {answer:?}"
    );
    let page = answer
        .body
        .get(read.page_member())
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the read must report {}, got {answer:?}",
                read.page_member()
            )
        });
    let ids = page
        .iter()
        .map(|item| {
            item.get(read.id_member())
                .unwrap_or(&Value::Null)
                .to_string()
        })
        .collect();
    let next_token = answer
        .body
        .get("NextToken")
        .and_then(Value::as_str)
        .map(str::to_string);
    (ids, next_token)
}

/// The base64 alphabets `token` is the CANONICAL rendering in, by the name a failing
/// assertion calls each: the standard one (`A-Za-z0-9+/`) and the URL-safe one
/// (`A-Za-z0-9-_`), the two character sets `NextToken`'s own pattern spans.
///
/// Canonical means the round trip closes in that alphabet: the token decodes, and rendering
/// the bytes it decoded to reproduces the token character for character, so a value that
/// dropped its padding, carries a character the alphabet does not spell, or was written in
/// some other coding is canonical in neither. A token whose bytes need no character outside
/// `A-Za-z0-9` is canonical in BOTH, which is why this answers a set rather than one name:
/// what the rule needs is that one alphabet renders every read's tokens, not which.
fn canonical_alphabets(token: &str) -> Vec<&'static str> {
    let mut alphabets = Vec::new();
    if STANDARD
        .decode(token)
        .is_ok_and(|bytes| STANDARD.encode(bytes) == token)
    {
        alphabets.push("standard");
    }
    if URL_SAFE
        .decode(token)
        .is_ok_and(|bytes| URL_SAFE.encode(bytes) == token)
    {
        alphabets.push("url-safe");
    }
    alphabets
}

/// The reads under test, each over a collection holding more than one page's worth at
/// [`ONE_PER_PAGE`].
async fn reads() -> Vec<(&'static str, Client, Read)> {
    let answer_client = Client::new();
    let answer_host = created_id(
        &answer_client
            .create(minimal_create("token-form-answers", "tok-form-answers"))
            .await,
        "answer-host",
    );

    let lens_client = Client::new();

    let workload_client = Client::new();
    for index in 0..ITEM_COUNT {
        let answer = workload_client
            .create(minimal_create(
                &format!("token-form-{index}"),
                &format!("tok-form-workload-{index}"),
            ))
            .await;
        created_id(&answer, &format!("workload-{index}"));
    }

    let profile_client = Client::new();
    for index in 0..ITEM_COUNT {
        created_profile(&profile_client, &format!("token-form-{index}")).await;
    }

    let milestone_client = Client::new();
    let milestone_host = created_id(
        &milestone_client
            .create(minimal_create("token-form-milestones", "tok-form-host"))
            .await,
        "milestone-host",
    );
    for number in 1..=ITEM_COUNT {
        let answer = milestone_client
            .send(
                "POST",
                &format!("/workloads/{milestone_host}/milestones"),
                Some(json!({
                    "MilestoneName": format!("token-form-{number}"),
                    "ClientRequestToken": format!("tok-form-milestone-{number}"),
                })),
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "case \"milestone-{number}\": expected CreateMilestone 200, got {answer:?}"
        );
    }

    vec![
        ("ListAnswers", answer_client, Read::Answers(answer_host)),
        ("ListLenses", lens_client, Read::Lenses),
        ("ListWorkloads", workload_client, Read::Workloads),
        ("ListProfiles", profile_client, Read::Profiles),
        (
            "ListMilestones",
            milestone_client,
            Read::Milestones(milestone_host),
        ),
    ]
}

/// Rules 1 to 4, over every read under test.
#[tokio::test]
async fn every_paginated_read_renders_its_next_token_in_one_canonical_form() {
    // The alphabets every read so far renders its tokens in canonically — the intersection,
    // which rule 2 requires to stay non-empty across the whole table.
    let mut shared: Option<Vec<&'static str>> = None;

    for (operation, client, read) in reads().await {
        // What one full page reports, which is what the resumed page below is checked
        // against, and the case where no token is owed at all.
        let whole = format!("{operation}/whole-collection");
        let (expected, whole_token) = page_of(&client, &read, WHOLE_PAGE, None, &whole).await;
        assert!(
            expected.len() >= ITEM_COUNT,
            "case {whole:?}: expected at least {ITEM_COUNT} item(s) to page over, got {expected:?}"
        );
        assert_eq!(
            whole_token, None,
            "case {whole:?}: a page holding every item carries no NextToken, got {whole_token:?}"
        );

        let first = format!("{operation}/first-page");
        let (page, token) = page_of(&client, &read, ONE_PER_PAGE, None, &first).await;
        assert_eq!(
            page.len(),
            ONE_PER_PAGE,
            "case {first:?}: expected a page of {ONE_PER_PAGE}, got {page:?}"
        );
        let issued = token.unwrap_or_else(|| {
            panic!("case {first:?}: a page with items left behind must carry a NextToken")
        });

        // Rule 1: every character is inside the member's modelled class.
        assert!(
            !issued.is_empty()
                && issued
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=' | '_' | '-')),
            "case {first:?}: a NextToken must satisfy ^[A-Za-z0-9+/=_-]+$, got {issued:?}"
        );

        // Rule 2: a canonical base64 rendering, in an alphabet shared with every other read.
        let canonical = canonical_alphabets(&issued);
        assert!(
            !canonical.is_empty(),
            "case {first:?}: a NextToken must be the canonical base64 rendering of the bytes \
             it carries, got {issued:?}"
        );
        let narrowed: Vec<&'static str> = match &shared {
            None => canonical.clone(),
            Some(previous) => previous
                .iter()
                .copied()
                .filter(|alphabet| canonical.contains(alphabet))
                .collect(),
        };
        assert!(
            !narrowed.is_empty(),
            "case {first:?}: every paginated read must render its NextToken in ONE alphabet; \
             {issued:?} is canonical in {canonical:?}, the reads before it in {shared:?}"
        );
        shared = Some(narrowed);

        // Rule 3: the same position asked for again is the same token.
        let again = format!("{operation}/asked-again");
        let (ids, token_again) = page_of(&client, &read, ONE_PER_PAGE, None, &again).await;
        assert_eq!(
            ids, page,
            "case {again:?}: the same read must report the same page, got {ids:?}"
        );
        assert_eq!(
            token_again.as_deref(),
            Some(issued.as_str()),
            "case {again:?}: two mints of one position must be the same token"
        );

        // Rule 4: the token, handed back exactly as issued, serves the page after it.
        let resumed = format!("{operation}/resumed-page");
        let (ids, _) = page_of(&client, &read, ONE_PER_PAGE, Some(&issued), &resumed).await;
        assert_eq!(
            ids,
            expected[page.len()..page.len() + ONE_PER_PAGE].to_vec(),
            "case {resumed:?}: the issued token must serve the page after {page:?}, of the \
             collection {expected:?}"
        );
    }
}
