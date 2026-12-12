// SPDX-License-Identifier: CC0-1.0

//! The `NextToken` a paginated read of this service issues names a position in the SELECTION
//! it was issued for, and in no other.
//!
//! RULE under test: a continuation token is the service's own —
//! `ActivitiesType$NextToken` is "a string that indicates that the response contains more
//! items than can be returned in a single response. To receive additional items, specify this
//! string for the NextToken value when requesting the next set of items"
//! (`smithy_query(query="doc",shape="ActivitiesType",member="NextToken")`), and the input
//! member adds that a caller "received this token from a previous call" — so a paginated read
//! of this service:
//!
//! 1. resumes a token it issued for THE SELECTION presenting it, at the first item its page
//!    did not hold;
//! 2. refuses every other value — one it never issued, one a caller assembled from a position,
//!    and one it issued for ANOTHER selection (another read, another resource, other criteria)
//!    — with that read's own refusal, which names the token the caller sent;
//! 3. discloses nothing of the position inside the token: it is not a rendering of that
//!    position, nor of any payload carrying it, in any encoding, so a caller cannot read a
//!    position out of a token or write one for a position it was never offered.
//!
//! The tables span what the rule generalises over: the read (the activities of a group, the
//! groups of the account, the tags of those groups), the criterion that makes one selection
//! differ from another (the resource named, a name filter, a tag filter, the account-wide read
//! against the group-scoped one), the page size a walk pages with, and the forms a value a
//! caller could write takes (a bare position, a counter, a marked payload, each in four
//! renderings).

use std::time::{Duration, Instant};

use ::base64::Engine as _;
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{
    borrowed, new_engine, p, query, router_with, tag_value, tag_values, xml_unescape,
};

/// The launch template the groups of this suite launch from: one of the suite-wide templates
/// `router_with` seeds into the account's own Amazon EC2 store.
const LAUNCH_TEMPLATE: &str = "lt-1";

/// The zone those groups place their instances in.
const ZONE: &str = "us-west-2a";

/// How many instances each group launches, and so how many activities its own log holds:
/// enough that a walk in pages of one is handed more than one cursor, so two positions can be
/// told apart.
const CAPACITY: usize = 3;

/// The two groups every table reads over: two resources of the same account, so a token
/// issued for one names an ordinal the other's list also holds.
const FIRST: &str = "asg-cursor-bound-one";
const SECOND: &str = "asg-cursor-bound-two";

/// The tag every group of this suite carries, under a value of its own: the list
/// `DescribeTags` pages, and the criterion one of its selections filters by.
const TAG_KEY: &str = "env";
const FIRST_TAG_VALUE: &str = "prod";
const SECOND_TAG_VALUE: &str = "staging";

/// How long a wait for the activity log to settle runs before it is called a failure.
///
/// A BACKSTOP, not a wait: the loop looks AGAIN until nothing is in progress, so this only
/// turns a state that never arrives into a failure instead of a hang.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long one look waits before looking again.
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// How a read refuses a `NextToken` it did not issue for the selection presenting it.
///
/// Each read serves its OWN sentence — the modelled `InvalidNextToken` stating the token in
/// the past tense, or the service-common `ValidationError` naming the member and the value
/// submitted for it — so the form belongs to the row rather than being one sentence assumed
/// for every read. Written out here rather than taken from the implementation, so a wrong
/// sentence in the implementation cannot make a row pass.
#[derive(Debug, Clone, Copy)]
enum Refusal {
    /// The modelled error, in the past tense: `DescribeScalingActivities` and
    /// `DescribeAutoScalingGroups`.
    PastTense,
    /// The member value violation: `DescribeTags`.
    ValueViolation,
}

impl Refusal {
    /// The error code the refusal carries.
    fn code(self) -> &'static str {
        match self {
            Self::PastTense => "InvalidNextToken",
            Self::ValueViolation => "ValidationError",
        }
    }

    /// The whole message, with the token the caller sent as its only variable part.
    fn message(self, token: &str) -> String {
        match self {
            Self::PastTense => format!("The token '{token}' was invalid"),
            Self::ValueViolation => format!("NextToken: {token}"),
        }
    }
}

/// One paginated read, as a row of the tables below: the selection its cursor is issued for,
/// the selections of the same read that cursor must not resume, and how it refuses a cursor
/// that is not its own.
struct Read {
    /// What this row is called in a failure.
    case: &'static str,
    /// The awsQuery action.
    action: &'static str,
    /// The members stating the selection the cursor is issued FOR.
    selection: Vec<(String, String)>,
    /// Selections of the SAME read the cursor must not resume: the case name and its members.
    /// Each holds an item at the ordinal the cursor names, which the test checks, so a read
    /// that ignored the selection would serve a page rather than refuse.
    others: Vec<(&'static str, Vec<(String, String)>)>,
    /// The element each item of this read's list is reported under.
    item: &'static str,
    /// How this read refuses a cursor it did not issue for the selection presenting it.
    refusal: Refusal,
}

/// The reads this suite tables, over the two groups and their tags.
fn reads() -> Vec<Read> {
    vec![
        Read {
            case: "the scaling activities of one group",
            action: "DescribeScalingActivities",
            selection: vec![p("AutoScalingGroupName", FIRST)],
            others: vec![
                (
                    "the activities of the OTHER group",
                    vec![p("AutoScalingGroupName", SECOND)],
                ),
                ("the account-wide activity log", Vec::new()),
            ],
            item: "ActivityId",
            refusal: Refusal::PastTense,
        },
        Read {
            case: "the Auto Scaling groups of the account",
            action: "DescribeAutoScalingGroups",
            selection: Vec::new(),
            others: vec![(
                "the same read with the instances of each group left out",
                vec![p("IncludeInstances", "false")],
            )],
            item: "AutoScalingGroupName",
            refusal: Refusal::PastTense,
        },
        Read {
            case: "the tags of the groups of the account",
            action: "DescribeTags",
            selection: Vec::new(),
            others: vec![(
                "the tags selected by the key every group carries",
                vec![
                    p("Filters.member.1.Name", "key"),
                    p("Filters.member.1.Values.member.1", TAG_KEY),
                ],
            )],
            item: "Key",
            refusal: Refusal::ValueViolation,
        },
    ]
}

/// Create `group` with `capacity` instances and one tag of its own.
async fn create_group(router: &MultiServiceRouter, group: &str, capacity: usize, tag: &str) {
    let params = vec![
        p("AutoScalingGroupName", group),
        p("LaunchTemplate.LaunchTemplateName", LAUNCH_TEMPLATE),
        p("MinSize", "0"),
        p("MaxSize", "5"),
        p("DesiredCapacity", capacity.to_string()),
        p("AvailabilityZones.member.1", ZONE),
        p("Tags.member.1.Key", TAG_KEY),
        p("Tags.member.1.Value", tag),
        p("Tags.member.1.PropagateAtLaunch", "false"),
    ];
    let (status, body) = query(router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "CreateAutoScalingGroup for {group}: expected 200, got {status}: {body}"
    );
}

/// Look again at `group`'s activity log until it holds `capacity` activities and none of them
/// is still running, so every table below reads a list that does not move under it.
async fn settled_log(router: &MultiServiceRouter, group: &str, capacity: usize) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let params = vec![p("AutoScalingGroupName", group)];
        let (status, body) =
            query(router, "DescribeScalingActivities", &borrowed(&params)).await;
        assert_eq!(
            status, 200,
            "settling the log of {group}: expected 200, got {status}: {body}"
        );
        let codes = tag_values(&body, "StatusCode");
        if codes.len() == capacity
            && codes
                .iter()
                .all(|code| code != "InProgress" && code != "PreInService")
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the log of {group} never settled on {capacity} finished activities, got {body}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// One emulator holding the two settled groups and their tags.
async fn two_settled_groups() -> MultiServiceRouter {
    let router = router_with(new_engine());
    create_group(&router, FIRST, CAPACITY, FIRST_TAG_VALUE).await;
    create_group(&router, SECOND, CAPACITY, SECOND_TAG_VALUE).await;
    settled_log(&router, FIRST, CAPACITY).await;
    settled_log(&router, SECOND, CAPACITY).await;
    router
}

/// Answer one read, with the selection and the pagination members a case states.
async fn answer(
    router: &MultiServiceRouter,
    action: &str,
    selection: &[(String, String)],
    extra: &[(String, String)],
) -> (u16, String) {
    let mut params = selection.to_vec();
    params.extend(extra.iter().cloned());
    query(router, action, &borrowed(&params)).await
}

/// The items one served read reports, in the order it reports them.
async fn items(
    router: &MultiServiceRouter,
    case: &str,
    read: &Read,
    selection: &[(String, String)],
    extra: &[(String, String)],
) -> Vec<String> {
    let (status, body) = answer(router, read.action, selection, extra).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {} expected 200, got {status}: {body}",
        read.action
    );
    tag_values(&body, read.item)
}

/// Assert that `token` names no page of `selection`, with the refusal `read` serves.
async fn refused(
    router: &MultiServiceRouter,
    case: &str,
    read: &Read,
    selection: &[(String, String)],
    token: &str,
) {
    let (status, body) = answer(
        router,
        read.action,
        selection,
        &[p("NextToken", token.to_string())],
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: the token {token:?} names no page, got {status}: {body}"
    );
    assert_eq!(
        tag_value(&body, "Code"),
        read.refusal.code(),
        "case {case:?}: expected the code {:?}, got {body}",
        read.refusal.code()
    );
    assert_eq!(
        xml_unescape(&tag_value(&body, "Message")),
        read.refusal.message(token),
        "case {case:?}: the refusal must state the token the caller sent, got {body}"
    );
}

/// The first page of one item of `selection`, and the cursor it issues.
async fn first_cursor(
    router: &MultiServiceRouter,
    case: &str,
    read: &Read,
    selection: &[(String, String)],
) -> String {
    let (status, body) = answer(
        router,
        read.action,
        selection,
        &[p("MaxRecords", "1".to_string())],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: {} expected 200, got {status}: {body}",
        read.action
    );
    let token = xml_unescape(&tag_value(&body, "NextToken"));
    assert!(
        !token.is_empty(),
        "case {case:?}: a page that stops short of the list must issue a cursor, got {body}"
    );
    token
}

/// RULE 1 and 2: the cursor a read issues resumes ITS selection at the item its page did not
/// hold, and names no page of any other selection of the same read.
#[tokio::test]
async fn a_cursor_resumes_only_the_selection_it_was_issued_for() {
    let router = two_settled_groups().await;

    for read in reads() {
        let case = read.case;
        // The whole list of the selection the cursor is issued for, as the unpaged read
        // reports it: the order the resumed page must continue.
        let whole = items(&router, case, &read, &read.selection, &[]).await;
        assert!(
            whole.len() >= 2,
            "case {case:?}: the selection must hold more than one item for a cursor to be \
             issued at all, got {whole:?}"
        );

        let token = first_cursor(&router, case, &read, &read.selection).await;
        // The control: its OWN selection resumes at the first item the page did not hold, so
        // no row below passes by refusing every cursor.
        let resumed = items(
            &router,
            case,
            &read,
            &read.selection,
            &[p("NextToken", token.clone())],
        )
        .await;
        assert_eq!(
            resumed,
            whole[1..].to_vec(),
            "case {case:?}: the issued cursor must resume at the item its page did not hold"
        );

        for (other_case, other) in &read.others {
            let other_case = format!("{case}: a cursor of that selection sent to {other_case}");
            // The other selection HOLDS an item at the ordinal the cursor names, so a read
            // that ignored the selection would serve a page here rather than refuse: without
            // this the refusal would prove nothing.
            let other_items = items(&router, &other_case, &read, other, &[]).await;
            assert!(
                other_items.len() > 1,
                "case {other_case:?}: the other selection must hold an item at the ordinal \
                 the cursor names, got {other_items:?}"
            );
            refused(&router, &other_case, &read, other, &token).await;
        }
    }
}

/// RULE 2 and 3: a cursor states no position a caller could have written, and no value a
/// caller writes for a position names a page.
#[tokio::test]
async fn a_cursor_states_no_position_a_caller_could_write() {
    let router = two_settled_groups().await;
    let read = Read {
        case: "the scaling activities of one group",
        action: "DescribeScalingActivities",
        selection: vec![p("AutoScalingGroupName", FIRST)],
        others: Vec::new(),
        item: "ActivityId",
        refusal: Refusal::PastTense,
    };
    let case = read.case;

    // One row per page size the rule generalises over, from a page of one up to a page wider
    // than the whole list: every cursor the walk is handed, with the position it resumes at.
    let mut issued: Vec<(usize, String)> = Vec::new();
    for size in 1..=CAPACITY + 1 {
        let mut walked = 0_usize;
        let mut token = String::new();
        loop {
            let mut extra = vec![p("MaxRecords", size.to_string())];
            if !token.is_empty() {
                extra.push(p("NextToken", token.clone()));
            }
            let (status, body) = answer(&router, read.action, &read.selection, &extra).await;
            assert_eq!(
                status, 200,
                "case {case:?}: pages of {size}: expected 200, got {status}: {body}"
            );
            walked += tag_values(&body, read.item).len();
            token = xml_unescape(&tag_value(&body, "NextToken"));
            if token.is_empty() {
                break;
            }
            issued.push((walked, token.clone()));
        }
        assert_eq!(
            walked, CAPACITY,
            "case {case:?}: pages of {size}: the walk must report every activity once"
        );
    }
    assert!(
        !issued.is_empty(),
        "case {case:?}: a walk in pages of one must have been handed a cursor"
    );

    for (position, token) in &issued {
        // The cursor is no rendering of the position, in any form a caller could write it:
        // neither a position nor a payload carrying one, in any of the encodings below.
        for (form, written) in written_positions(*position) {
            assert_ne!(
                token, &written,
                "case {case:?}: the cursor for position {position} must not be {form}"
            );
        }
        // Nor is the position readable in the cursor's own bytes: whatever the cursor
        // decodes to under either base64 alphabet, no payload carrying the position is in it.
        for decoded in decodings(token) {
            for (form, written) in written_positions(*position) {
                assert!(
                    written.len() < MEANINGFUL_DISCLOSURE || !decoded.contains(&written),
                    "case {case:?}: the cursor for position {position} must not carry {form} \
                     in its bytes, got {decoded:?}"
                );
            }
        }
    }

    // And no value a caller writes for a position names a page, whichever position it names:
    // the first page, which no cursor is ever issued for, the ones inside the list, and ones
    // past its end.
    for position in [0, 1, CAPACITY, CAPACITY + 9] {
        for (form, written) in written_positions(position) {
            let case = format!("{case}: {form} for position {position}");
            refused(&router, &case, &read, &read.selection, &written).await;
        }
    }

    // One position, one cursor: two positions never share a cursor, and reading the same page
    // again issues the same one, because a read changes nothing a later caller sees.
    let mut distinct: Vec<&String> = issued.iter().map(|(_, token)| token).collect();
    distinct.sort();
    distinct.dedup();
    let positions: Vec<usize> = {
        let mut positions: Vec<usize> = issued.iter().map(|(position, _)| *position).collect();
        positions.sort_unstable();
        positions.dedup();
        positions
    };
    assert_eq!(
        distinct.len(),
        positions.len(),
        "case {case:?}: each position must have its own cursor, got {issued:?}"
    );
    let again = first_cursor(&router, case, &read, &read.selection).await;
    let (_, first_token) = issued
        .iter()
        .find(|(position, _)| *position == 1)
        .expect("the walk in pages of one was handed a cursor for the second item");
    assert_eq!(
        &again, first_token,
        "case {case:?}: one position of one selection must travel as one cursor"
    );
}

/// RULE 2: a cursor one read issued names no page of ANOTHER read, however alike the lists
/// they page are.
#[tokio::test]
async fn a_cursor_of_one_read_names_no_page_of_another() {
    let router = two_settled_groups().await;
    let reads = reads();

    for issuer in &reads {
        let token = first_cursor(&router, issuer.case, issuer, &issuer.selection).await;
        for other in &reads {
            if other.action == issuer.action {
                continue;
            }
            let case = format!(
                "a cursor of {} sent to {}",
                issuer.action, other.action
            );
            // The read presented with the cursor holds an item at the ordinal it names, so a
            // read that ignored which list the cursor belongs to would serve a page.
            let its_own = items(&router, &case, other, &other.selection, &[]).await;
            assert!(
                its_own.len() > 1,
                "case {case:?}: the read presented with the cursor must hold an item at that \
                 ordinal, got {its_own:?}"
            );
            refused(&router, &case, other, &other.selection, &token).await;
        }
    }
}

/// How many characters a value has to be before finding it inside a cursor says anything: a
/// short run of characters turns up in a rendering, and in a sealed cursor's random-looking
/// bytes, by chance, while a longer payload does not.
const MEANINGFUL_DISCLOSURE: usize = 4;

/// Every value a caller could write for `position`, as the case name and the string sent.
///
/// The payloads are the forms a client reading a cursor as a counter would write — the bare
/// position, a counter spelling, a marked offset, and one marked with the read's own name —
/// each in the renderings a cursor could plausibly travel in: as written, base64 under both
/// alphabets, and hexadecimal.
fn written_positions(position: usize) -> Vec<(String, String)> {
    let payloads = [
        position.to_string(),
        format!("next-{position}"),
        format!("offset:{position}"),
        format!("autoscaling:offset:{position}"),
        format!("DescribeScalingActivities:{position}"),
    ];
    let mut written = Vec::new();
    for payload in payloads {
        written.push((format!("the position written as {payload:?}"), payload.clone()));
        written.push((
            format!("{payload:?} in url-safe base64"),
            ::base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&payload),
        ));
        written.push((
            format!("{payload:?} in base64"),
            ::base64::engine::general_purpose::STANDARD.encode(&payload),
        ));
        written.push((
            format!("{payload:?} in hexadecimal"),
            ::hex::encode(&payload),
        ));
    }
    written
}

/// What `token` decodes to under either base64 alphabet, as text, for the disclosure check:
/// a cursor that carried a readable payload would show it here.
fn decodings(token: &str) -> Vec<String> {
    [
        ::base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(token),
        ::base64::engine::general_purpose::STANDARD.decode(token),
    ]
    .into_iter()
    .flatten()
    .map(|bytes| String::from_utf8_lossy(&bytes).to_string())
    .collect()
}
