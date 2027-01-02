// SPDX-License-Identifier: CC0-1.0

//! `SearchUsers` over the user accounts one instance holds, driven over HTTP through the same
//! `MultiServiceRouter` the emulator serves with.
//!
//! The rule under test: a control-plane search reports the stored resources of the instance it
//! is scoped to that its criteria and its search filter admit — a leaf condition comparing one
//! documented field the way its comparison names, sub-conditions joined by AND or OR, and tag
//! conditions read as an OR of ANDs — in ascending identifier order, with
//! `ApproximateTotalCount` counting every match rather than the page.
//!
//! Each rule is asserted over a TABLE of inputs rather than one recorded call:
//!
//! * the three comparisons the model's enum declares, over the six fields its own note
//!   documents (`Username`, `FirstName`, `LastName`, `RoutingProfileId`, `SecurityProfileId`,
//!   `resourceId`), including a field whose member is a LIST, plus AND and OR nodes over them,
//!   a field no account publishes and criteria that match nothing;
//! * the tag filter in each of the three forms it takes — one condition, an AND list and an OR
//!   of AND lists — and the user attribute filter in each of its own, beside a condition on a
//!   hierarchy group and one on a proficiency list, which no stored account holds;
//! * the page the search cuts, walked a page at a time to the end, with the count every page
//!   reports and a cursor this service never issued;
//! * the summary each match is reported as, against the read behind it;
//! * an instance label the service could never have minted, and one it does not hold.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::state::INVALID_NEXT_TOKEN_MESSAGE;

use super::harness::{connect_managed, Answer, Connect, ABSENT_ID, RESOURCE_NOT_FOUND};

/// A password of the form the model's `Password` documents — at least one lowercase letter, one
/// uppercase letter and one digit, 8 to 64 characters
/// (`smithy_query(query="operation",operation="CreateUser")` -> `Password` pattern). A
/// Connect-managed instance's user carries one.
const PASSWORD: &str = "Passw0rdExample";

/// `SearchUsers`: `POST /search-users`, with the whole request in the body.
async fn search(connect: &Connect, body: Value) -> Answer {
    connect.send_answer("POST", "/search-users", Some(body)).await
}

/// The `Message` of a refusal, or the whole body when it carries none.
fn message_of(answer: &Answer) -> String {
    answer.body["message"]
        .as_str()
        .or_else(|| answer.body["Message"].as_str())
        .map_or_else(|| answer.body.to_string(), str::to_string)
}

/// One account the fixture creates: the name it signs in under, the names of its identity, how
/// many of the fixture's security profiles it is granted, and which routing profile it takes
/// contacts under. The tags it carries are stated by [`tags_of`].
struct Account {
    username: &'static str,
    identity: Option<(&'static str, &'static str)>,
    security_profiles: usize,
    routing_profile: usize,
}

/// The instance every table below searches, and the identifiers its fixture minted.
struct Fixture {
    connect: Connect,
    instance_id: String,
    /// The user identifier of every account, by the name it was created under.
    user_ids: BTreeMap<String, String>,
    /// The security profiles the instance holds, in the order they were created.
    security_profile_ids: Vec<String>,
    /// The routing profiles the instance holds, in the order they were created.
    routing_profile_ids: Vec<String>,
}

/// `CreateRoutingProfile`, handing back the identifier it minted.
async fn create_routing_profile(connect: &Connect, instance_id: &str, name: &str) -> String {
    let (outbound_queue_id, _) = connect.born_queue(instance_id).await;
    let created = connect
        .send_answer(
            "PUT",
            &format!("/routing-profiles/{instance_id}"),
            Some(json!({
                "Name": name,
                "Description": "A profile a searched user takes contacts under",
                "DefaultOutboundQueueId": outbound_queue_id,
                "MediaConcurrencies": [{ "Channel": "VOICE", "Concurrency": 1 }],
            })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "CreateRoutingProfile {name}: got {} {}",
        created.status, created.body
    );
    created.body["RoutingProfileId"]
        .as_str()
        .unwrap_or_else(|| panic!("a RoutingProfileId, got {}", created.body))
        .to_string()
}

/// `CreateSecurityProfile`, handing back the identifier it minted.
async fn create_security_profile(connect: &Connect, instance_id: &str, name: &str) -> String {
    let created = connect
        .send_answer(
            "PUT",
            &format!("/security-profiles/{instance_id}"),
            Some(json!({ "SecurityProfileName": name })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "CreateSecurityProfile {name}: got {} {}",
        created.status, created.body
    );
    created.body["SecurityProfileId"]
        .as_str()
        .unwrap_or_else(|| panic!("a SecurityProfileId, got {}", created.body))
        .to_string()
}

/// `CreateUser`: `PUT /users/{InstanceId}`.
async fn create_account(connect: &Connect, instance_id: &str, body: Value) -> Answer {
    connect
        .send_answer("PUT", &format!("/users/{instance_id}"), Some(body))
        .await
}

/// `DescribeUser`: `GET /users/{InstanceId}/{UserId}`.
async fn read_account(connect: &Connect, instance_id: &str, user_id: &str) -> Answer {
    connect
        .send_answer("GET", &format!("/users/{instance_id}/{user_id}"), None)
        .await
}

/// The accounts every table searches: four users of one instance, differing in the fields a
/// condition names, in how many security profiles they are granted, in the routing profile they
/// take contacts under and in the tags a filter names.
const ACCOUNTS: [Account; 4] = [
    Account {
        username: "asmith",
        identity: Some(("Ada", "Smith")),
        security_profiles: 1,
        routing_profile: 0,
    },
    Account {
        username: "bsmith",
        identity: Some(("Bob", "Smith")),
        security_profiles: 2,
        routing_profile: 0,
    },
    Account {
        username: "cjones",
        identity: Some(("Cleo", "Jones")),
        security_profiles: 3,
        routing_profile: 1,
    },
    Account {
        username: "dagent",
        identity: None,
        security_profiles: 1,
        routing_profile: 1,
    },
];

/// The tags each account of [`ACCOUNTS`] carries, by the name it is created under: written here
/// rather than in the row because the modelled `TagMap` admits no empty map
/// (`smithy_query(query="shape",shape="TagMap")` -> length min 1), so an account carrying none
/// sends the member not at all.
fn tags_of(username: &str) -> Value {
    match username {
        "asmith" => json!({ "team": "sales", "tier": "gold" }),
        "bsmith" => json!({ "team": "support" }),
        "dagent" => json!({ "tier": "gold" }),
        _ => Value::Null,
    }
}

/// One instance holding two routing profiles, three security profiles and the four accounts of
/// [`ACCOUNTS`] — every resource minted through the surface that owns it rather than written
/// into the store by this suite.
async fn instance_with_users(alias: &str) -> Fixture {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed(alias)).await;
    let mut routing_profile_ids = Vec::new();
    for name in ["Agents", "Night"] {
        routing_profile_ids.push(create_routing_profile(&connect, &instance_id, name).await);
    }
    let mut security_profile_ids = Vec::new();
    for index in 0..3 {
        security_profile_ids
            .push(create_security_profile(&connect, &instance_id, &format!("Profile{index}")).await);
    }
    let mut user_ids = BTreeMap::new();
    for account in &ACCOUNTS {
        let mut body = json!({
            "Username": account.username,
            "Password": PASSWORD,
            "RoutingProfileId": routing_profile_ids[account.routing_profile],
            "SecurityProfileIds": &security_profile_ids[..account.security_profiles],
            "PhoneConfig": { "PhoneType": "SOFT_PHONE", "AfterContactWorkTimeLimit": 30 },
        });
        if let Some((first, last)) = account.identity {
            body["IdentityInfo"] = json!({ "FirstName": first, "LastName": last });
        }
        let tags = tags_of(account.username);
        if !tags.is_null() {
            body["Tags"] = tags;
        }
        let created = create_account(&connect, &instance_id, body).await;
        assert_eq!(
            created.status,
            200,
            "CreateUser {:?}: got {} {}",
            account.username,
            created.status,
            message_of(&created)
        );
        let id = created.body["UserId"]
            .as_str()
            .unwrap_or_else(|| panic!("a UserId for {:?}, got {}", account.username, created.body))
            .to_string();
        user_ids.insert(account.username.to_string(), id);
    }
    Fixture {
        connect,
        instance_id,
        user_ids,
        security_profile_ids,
        routing_profile_ids,
    }
}

/// The user names a search answered with, in the order it reported them.
fn usernames_of(answer: &Answer) -> Vec<String> {
    answer.body["Users"]
        .as_array()
        .unwrap_or_else(|| panic!("a Users list, got {}", answer.body))
        .iter()
        .map(|entry| {
            entry["Username"]
                .as_str()
                .unwrap_or_else(|| panic!("a Username on every entry, got {entry}"))
                .to_string()
        })
        .collect()
}

/// A search that has to be served, with the matched names sorted so a row states a SET.
async fn matched(connect: &Connect, case: &str, body: Value) -> (Vec<String>, i64) {
    let answer = search(connect, body).await;
    assert_eq!(
        answer.status,
        200,
        "case {case:?}: expected HTTP 200, got {} {}",
        answer.status,
        message_of(&answer)
    );
    let mut names = usernames_of(&answer);
    names.sort();
    let count = answer.body["ApproximateTotalCount"]
        .as_i64()
        .unwrap_or_else(|| panic!("case {case:?}: an ApproximateTotalCount, got {}", answer.body));
    (names, count)
}

/// The names a row expects, as the sorted set [`matched`] hands back.
fn want(names: &[&str]) -> Vec<String> {
    let mut want: Vec<String> = names.iter().map(|name| (*name).to_string()).collect();
    want.sort();
    want
}

/// A leaf criteria node on `field`, comparing `value` the way `comparison` names.
fn on(field: &str, value: &str, comparison: &str) -> Value {
    json!({
        "StringCondition": {
            "FieldName": field,
            "Value": value,
            "ComparisonType": comparison,
        }
    })
}

/// Assert one table of `(case, criteria, search filter, expected names)` rows against the
/// fixture: every row is one search, whose matches and count the row states.
async fn assert_rows(fixture: &Fixture, rows: Vec<(&str, Value, Value, Vec<String>)>) {
    for (case, criteria, filter, expected) in rows {
        let mut body = json!({ "InstanceId": fixture.instance_id });
        if !criteria.is_null() {
            body["SearchCriteria"] = criteria;
        }
        if !filter.is_null() {
            body["SearchFilter"] = filter;
        }
        let (actual, count) = matched(&fixture.connect, case, body).await;
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
        let expected_count = i64::try_from(expected.len()).expect("a small count");
        assert_eq!(
            count, expected_count,
            "case {case:?}: expected ApproximateTotalCount {expected_count}, got {count}"
        );
    }
}

/// RULE: the criteria admit the stored accounts whose named field relates to the value the way
/// the comparison names, with AND and OR nodes joining those conditions, and the answer counts
/// every match.
///
/// The rows cross the three comparisons with the six fields the model documents — including
/// `SecurityProfileId`, whose member is a LIST, so any profile the account is granted admits it
/// — the two ways conditions are joined, a field no account publishes, a field an account
/// holds no value for, and criteria nothing matches.
#[tokio::test]
async fn the_criteria_admit_the_users_their_conditions_name() {
    let fixture = instance_with_users("usearch").await;
    let asmith = fixture.user_ids["asmith"].clone();
    let shared_profile = fixture.security_profile_ids[1].clone();
    let only_cleo = fixture.security_profile_ids[2].clone();
    let night = fixture.routing_profile_ids[1].clone();
    let rows = vec![
        (
            "no criteria at all",
            Value::Null,
            Value::Null,
            want(&["asmith", "bsmith", "cjones", "dagent"]),
        ),
        (
            "an exact user name",
            on("Username", "asmith", "EXACT"),
            Value::Null,
            want(&["asmith"]),
        ),
        (
            "an exact user name that is only a prefix",
            on("Username", "asmit", "EXACT"),
            Value::Null,
            want(&[]),
        ),
        (
            "a user name prefix",
            on("Username", "a", "STARTS_WITH"),
            Value::Null,
            want(&["asmith"]),
        ),
        (
            "a user name fragment",
            on("Username", "smith", "CONTAINS"),
            Value::Null,
            want(&["asmith", "bsmith"]),
        ),
        (
            "a first name",
            on("FirstName", "Ada", "EXACT"),
            Value::Null,
            want(&["asmith"]),
        ),
        (
            "a last name two accounts share",
            on("LastName", "Smith", "EXACT"),
            Value::Null,
            want(&["asmith", "bsmith"]),
        ),
        (
            "a last name prefix",
            on("LastName", "Jo", "STARTS_WITH"),
            Value::Null,
            want(&["cjones"]),
        ),
        (
            "the routing profile two accounts take contacts under",
            on("RoutingProfileId", &night, "EXACT"),
            Value::Null,
            want(&["cjones", "dagent"]),
        ),
        (
            "a security profile granted to the accounts that hold several",
            on("SecurityProfileId", &shared_profile, "EXACT"),
            Value::Null,
            want(&["bsmith", "cjones"]),
        ),
        (
            "a security profile only one account is granted",
            on("SecurityProfileId", &only_cleo, "EXACT"),
            Value::Null,
            want(&["cjones"]),
        ),
        (
            "the resource identifier",
            on("resourceId", &asmith, "EXACT"),
            Value::Null,
            want(&["asmith"]),
        ),
        (
            "an AND of a last name and a routing profile",
            json!({
                "AndConditions": [
                    on("LastName", "Smith", "EXACT"),
                    on("Username", "b", "STARTS_WITH"),
                ]
            }),
            Value::Null,
            want(&["bsmith"]),
        ),
        (
            "an OR of two user names",
            json!({
                "OrConditions": [
                    on("Username", "cjones", "EXACT"),
                    on("Username", "dagent", "EXACT"),
                ]
            }),
            Value::Null,
            want(&["cjones", "dagent"]),
        ),
        (
            "a field no account publishes",
            on("Arn", "agent", "CONTAINS"),
            Value::Null,
            want(&[]),
        ),
        (
            "a first name the account without an identity holds none of",
            on("FirstName", "dagent", "CONTAINS"),
            Value::Null,
            want(&[]),
        ),
        (
            "a user name nothing carries",
            on("Username", "equeen", "CONTAINS"),
            Value::Null,
            want(&[]),
        ),
    ];
    assert_rows(&fixture, rows).await;
}

/// RULE: the search filter's tag conditions admit the accounts whose tags satisfy them, its
/// OR-of-AND input being satisfied by any one inner list, and they narrow the same answer the
/// criteria do — in the filter's tag member and in its user attribute member alike.
#[tokio::test]
async fn the_search_filter_narrows_by_the_tags_a_user_carries() {
    let fixture = instance_with_users("utags").await;
    let condition = |key: &str, value: &str| json!({ "TagKey": key, "TagValue": value });
    let rows = vec![
        (
            "one tag condition",
            Value::Null,
            json!({ "TagFilter": { "TagCondition": condition("team", "sales") } }),
            want(&["asmith"]),
        ),
        (
            "a tag two accounts carry",
            Value::Null,
            json!({ "TagFilter": { "TagCondition": condition("tier", "gold") } }),
            want(&["asmith", "dagent"]),
        ),
        (
            "an AND of two tags",
            Value::Null,
            json!({
                "TagFilter": {
                    "AndConditions": [condition("team", "sales"), condition("tier", "gold")]
                }
            }),
            want(&["asmith"]),
        ),
        (
            "an OR of two AND lists",
            Value::Null,
            json!({
                "TagFilter": {
                    "OrConditions": [
                        [condition("team", "support")],
                        [condition("tier", "gold")],
                    ]
                }
            }),
            want(&["asmith", "bsmith", "dagent"]),
        ),
        (
            "a tag nothing carries",
            Value::Null,
            json!({ "TagFilter": { "TagCondition": condition("team", "marketing") } }),
            want(&[]),
        ),
        (
            "a tag beside a user name fragment",
            on("Username", "smith", "CONTAINS"),
            json!({ "TagFilter": { "TagCondition": condition("tier", "gold") } }),
            want(&["asmith"]),
        ),
        (
            "the attribute filter's own tag condition",
            Value::Null,
            json!({ "UserAttributeFilter": { "TagCondition": condition("team", "support") } }),
            want(&["bsmith"]),
        ),
        (
            "an AND node of the attribute filter",
            Value::Null,
            json!({
                "UserAttributeFilter": {
                    "AndCondition": {
                        "TagConditions": [condition("team", "sales"), condition("tier", "gold")]
                    }
                }
            }),
            want(&["asmith"]),
        ),
        (
            "an OR of the attribute filter's AND nodes",
            Value::Null,
            json!({
                "UserAttributeFilter": {
                    "OrConditions": [
                        { "TagConditions": [condition("team", "support")] },
                        { "TagConditions": [condition("tier", "gold")] },
                    ]
                }
            }),
            want(&["asmith", "bsmith", "dagent"]),
        ),
        (
            "both members of the filter together",
            Value::Null,
            json!({
                "TagFilter": { "TagCondition": condition("tier", "gold") },
                "UserAttributeFilter": { "TagCondition": condition("team", "sales") },
            }),
            want(&["asmith"]),
        ),
    ];
    assert_rows(&fixture, rows).await;
}

/// RULE: a condition on something no stored account holds admits no account — the hierarchy
/// group an account belongs to, which this service stores for none of them, and the entries of
/// the proficiency list a `ListCondition` targets, which no account holds either.
#[tokio::test]
async fn a_condition_on_nothing_a_user_holds_admits_no_user() {
    let fixture = instance_with_users("uunheld").await;
    let group = json!({ "Value": ABSENT_ID, "HierarchyGroupMatchType": "EXACT" });
    let with_children = json!({ "Value": ABSENT_ID, "HierarchyGroupMatchType": "WITH_CHILD_GROUPS" });
    let rows = vec![
        (
            "a hierarchy group condition in the criteria",
            json!({ "HierarchyGroupCondition": group }),
            Value::Null,
            want(&[]),
        ),
        (
            "a hierarchy group condition matching child groups too",
            json!({ "HierarchyGroupCondition": with_children }),
            Value::Null,
            want(&[]),
        ),
        (
            "a hierarchy group condition in the attribute filter",
            Value::Null,
            json!({ "UserAttributeFilter": { "HierarchyGroupCondition": group } }),
            want(&[]),
        ),
        (
            "a hierarchy group condition on an attribute filter's AND node",
            Value::Null,
            json!({
                "UserAttributeFilter": {
                    "AndCondition": { "HierarchyGroupCondition": group }
                }
            }),
            want(&[]),
        ),
        (
            "a proficiency list condition",
            json!({
                "ListCondition": {
                    "TargetListType": "PROFICIENCIES",
                    "Conditions": [{
                        "StringCondition": {
                            "FieldName": "AttributeName",
                            "Value": "Spanish",
                            "ComparisonType": "EXACT",
                        }
                    }],
                }
            }),
            Value::Null,
            want(&[]),
        ),
        (
            "a proficiency list condition OR-ed with a user name",
            json!({
                "OrConditions": [
                    { "ListCondition": { "TargetListType": "PROFICIENCIES" } },
                    on("Username", "asmith", "EXACT"),
                ]
            }),
            Value::Null,
            want(&["asmith"]),
        ),
    ];
    assert_rows(&fixture, rows).await;
}

/// RULE: the page a search answers with carries at most the results the request asked for and a
/// token for what remains, every page counting all the matches; the last page carries no token,
/// and a token this service never issued is refused rather than read as the start of the scan.
#[tokio::test]
async fn the_search_pages_over_its_matches() {
    let fixture = instance_with_users("upages").await;
    let held: Vec<String> = {
        let mut sorted: Vec<String> = fixture.user_ids.values().cloned().collect();
        sorted.sort();
        sorted
    };

    for page_size in [1_i64, 2, 4, 500] {
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0;
        loop {
            let mut body = json!({ "InstanceId": fixture.instance_id, "MaxResults": page_size });
            if let Some(cursor) = token.as_deref() {
                body["NextToken"] = json!(cursor);
            }
            let answer = search(&fixture.connect, body).await;
            assert_eq!(
                answer.status,
                200,
                "case page size {page_size}: expected HTTP 200, got {} {}",
                answer.status,
                message_of(&answer)
            );
            let page = answer.body["Users"]
                .as_array()
                .unwrap_or_else(|| panic!("a Users list, got {}", answer.body))
                .len();
            assert!(
                i64::try_from(page).expect("a small page") <= page_size,
                "case page size {page_size}: a page carries at most {page_size} results, got \
                 {page}"
            );
            assert_eq!(
                answer.body["ApproximateTotalCount"].as_i64(),
                Some(i64::try_from(held.len()).expect("a small count")),
                "case page size {page_size}: every page counts all the matches, got {}",
                answer.body
            );
            walked.extend(
                answer.body["Users"]
                    .as_array()
                    .expect("a Users list")
                    .iter()
                    .map(|entry| {
                        entry["Id"]
                            .as_str()
                            .unwrap_or_else(|| panic!("an Id, got {entry}"))
                            .to_string()
                    }),
            );
            pages += 1;
            assert!(
                pages <= held.len() + 1,
                "case page size {page_size}: the walk must end, got {pages} pages"
            );
            match answer.body["NextToken"].as_str() {
                Some(next) => token = Some(next.to_string()),
                None => break,
            }
        }
        assert_eq!(
            walked, held,
            "case page size {page_size}: expected every user once in identifier order, got \
             {walked:?}"
        );
    }

    // A cursor this service never issued names no position in the scan, in the one sentence
    // every paginated operation of this service states for one.
    let refused = search(
        &fixture.connect,
        json!({ "InstanceId": fixture.instance_id, "NextToken": "not-a-cursor" }),
    )
    .await;
    assert_eq!(
        refused.status,
        400,
        "an unissued cursor is refused, got {} {}",
        refused.status,
        message_of(&refused)
    );
    assert_eq!(
        refused.error_code, "InvalidParameterException",
        "an unissued cursor is the modelled InvalidParameterException, got {}",
        refused.error_code
    );
    let actual = message_of(&refused);
    assert_eq!(
        actual, INVALID_NEXT_TOKEN_MESSAGE,
        "an unissued cursor states this service's one sentence for a page token, got {actual:?}"
    );
}

/// RULE: the summary a search reports is the STORED account — every member it declares reads
/// back as the create stored it and as the read behind the search reports it, and the members
/// the summary shape does not declare are reported by neither.
#[tokio::test]
async fn the_summary_reports_the_stored_account() {
    let fixture = instance_with_users("usummary").await;
    let answer = search(
        &fixture.connect,
        json!({ "InstanceId": fixture.instance_id }),
    )
    .await;
    assert_eq!(
        answer.status,
        200,
        "SearchUsers: got {} {}",
        answer.status,
        message_of(&answer)
    );
    let reported = answer.body["Users"]
        .as_array()
        .unwrap_or_else(|| panic!("a Users list, got {}", answer.body))
        .clone();
    assert_eq!(
        reported.len(),
        ACCOUNTS.len(),
        "every stored account is reported, got {}",
        answer.body
    );

    for summary in &reported {
        let username = summary["Username"].as_str().expect("a Username");
        let id = summary["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {username:?}: an Id, got {summary}"));
        assert_eq!(
            id, fixture.user_ids[username],
            "case {username:?}: the identifier the create minted, got {id}"
        );
        let read = read_account(&fixture.connect, &fixture.instance_id, id).await;
        assert_eq!(
            read.status,
            200,
            "case {username:?}: DescribeUser got {} {}",
            read.status,
            message_of(&read)
        );
        let user = &read.body["User"];
        // Every member the summary shape shares with the read is the same stored value
        // (`smithy_query(query="shape",shape="UserSearchSummary")`).
        for member in [
            "Arn",
            "Id",
            "Username",
            "RoutingProfileId",
            "SecurityProfileIds",
            "PhoneConfig",
            "Tags",
            "DirectoryUserId",
            "HierarchyGroupId",
        ] {
            assert_eq!(
                summary[member], user[member],
                "case {username:?}: {member} differs between the search and the read: {} vs {}",
                summary[member], user[member]
            );
        }
        // The identity is reported as the lite shape: the two name members, and nothing of the
        // addresses the full identity carries.
        assert_eq!(
            summary["IdentityInfo"]["FirstName"], user["IdentityInfo"]["FirstName"],
            "case {username:?}: FirstName differs, got {}",
            summary["IdentityInfo"]
        );
        assert_eq!(
            summary["IdentityInfo"]["LastName"], user["IdentityInfo"]["LastName"],
            "case {username:?}: LastName differs, got {}",
            summary["IdentityInfo"]
        );
        // `LastModifiedTime` and `LastModifiedRegion` are no members of the summary shape.
        for absent in ["LastModifiedTime", "LastModifiedRegion"] {
            assert!(
                summary.get(absent).is_none(),
                "case {username:?}: the summary declares no {absent}, got {summary}"
            );
        }
    }
}

/// RULE: the instance a search is scoped to is resolved before anything is reported — a label
/// the service could never have minted is the bad parameter it is, and one this account does not
/// hold is this plane's not-found sentence, never an empty page.
#[tokio::test]
async fn the_instance_a_search_names_is_resolved_first() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("uscope")).await;
    let cases: [(&str, &str, u16, &str, &str); 5] = [
        ("an instance this account holds", &instance_id, 200, "", ""),
        (
            "an identifier of the minted form that names nothing",
            ABSENT_ID,
            404,
            "ResourceNotFoundException",
            RESOURCE_NOT_FOUND,
        ),
        (
            "a label of no form this service mints",
            "not-an-instance",
            400,
            "InvalidParameterException",
            "Invalid parameter: InstanceId",
        ),
        (
            "an instance ARN",
            "arn:aws:connect:us-east-1:000000000000:instance/11111111-2222-3333-4444-555555555555",
            400,
            "InvalidParameterException",
            "Invalid parameter: InstanceId",
        ),
        (
            "an identifier one group short of the minted form",
            "11111111-2222-3333-4444",
            400,
            "InvalidParameterException",
            "Invalid parameter: InstanceId",
        ),
    ];
    for (case, label, status, error_code, message) in cases {
        let answer = search(&connect, json!({ "InstanceId": label })).await;
        assert_eq!(
            answer.status,
            status,
            "case {case:?}: expected HTTP {status}, got {} {}",
            answer.status,
            message_of(&answer)
        );
        if status == 200 {
            assert_eq!(
                usernames_of(&answer),
                Vec::<String>::new(),
                "case {case:?}: an instance holding no user reports an empty page, got {}",
                answer.body
            );
            assert_eq!(
                answer.body["ApproximateTotalCount"].as_i64(),
                Some(0),
                "case {case:?}: expected ApproximateTotalCount 0, got {}",
                answer.body
            );
            continue;
        }
        assert_eq!(
            answer.error_code, error_code,
            "case {case:?}: expected the modelled {error_code}, got {}",
            answer.error_code
        );
        let actual = message_of(&answer);
        assert_eq!(
            actual, message,
            "case {case:?}: expected message {message:?}, got {actual:?}"
        );
    }
}
