// SPDX-License-Identifier: CC0-1.0

//! The `tagSet` element a reported INSTANCE does not carry when it holds no tags, driven over
//! the wire the service actually speaks: `ec2Query` — an
//! `application/x-www-form-urlencoded` POST whose body carries `Action=<Operation>`, answered
//! with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! The rule under test: the live wire answers a reported `Instance` with NO `tagSet` element at
//! all when the instance holds no tags, so this service writes none either — however the
//! instance came to hold none (nothing ever tagged it, or `DeleteTags` removed its last tag by
//! key, by key and value, or by naming no tag at all) and whichever operation reports the
//! instance. A tag list that holds anything is written exactly as before, and tagging an
//! instance again brings the element back: the omission is a reading of what the instance holds
//! now, not a one-way change to the record.
//!
//! The rows differ along what the rule generalises over: how the instance came to hold no tags,
//! how many tags it holds when it holds some, and which operation reports it. No row is the
//! specification.
//!
//! The shape-by-shape catalogue this is one entry of — and the shapes whose recorded answer
//! KEEPS the empty element — is covered by [`super::empty_tag_sets`]; this suite drives the
//! instance, which no other suite reports untagged.

use std::collections::BTreeMap;

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, tag_specification, tagging};
use super::wire::{child, child_text, document, param, set_items, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The AMI every launch here names.
const AMI: &str = "ami-0123456789abcdef0";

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

/// Launch one instance tagged with `tags` at the launch, and answer the launch's body beside
/// the instance id it minted.
async fn launch(
    case: &str,
    router: &MultiServiceRouter,
    tags: &[(&str, &str)],
) -> (String, String) {
    let mut params = vec![
        param("ImageId", AMI),
        param("MinCount", "1"),
        param("MaxCount", "1"),
    ];
    if !tags.is_empty() {
        params.extend(tag_specification("instance", tags));
    }
    let body = ok(case, router, "RunInstances", &params).await;
    let instance_id = element(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances reports no <instanceId>: {body}"));
    (instance_id, body)
}

/// The reported instance of a body: the element that carries an `instanceId` AND an
/// `instanceState`, so a reservation's own members and a tag item are never mistaken for it.
fn instance<'a, 'i>(
    case: &str,
    parsed: &'a roxmltree::Document<'i>,
    body: &str,
) -> roxmltree::Node<'a, 'i> {
    parsed
        .descendants()
        .find(|node| {
            node.is_element()
                && child(*node, "instanceId").is_some()
                && child(*node, "instanceState").is_some()
        })
        .unwrap_or_else(|| panic!("case {case:?}: no reported instance in {body}"))
}

/// Whether the reported instance of `body` carries a `tagSet` child element AT ALL.
///
/// The presence check reads the ELEMENT rather than its text, because a present-but-empty
/// container (`<tagSet/>`) carries no text: only element absence shows that no tag set was
/// reported.
fn reports_a_tag_set(case: &str, body: &str) -> bool {
    let parsed = document(case, body);
    child(instance(case, &parsed, body), "tagSet").is_some()
}

/// The tags the reported instance of `body` carries, as key -> value.
fn reported_tags(case: &str, body: &str) -> BTreeMap<String, String> {
    let parsed = document(case, body);
    set_items(instance(case, &parsed, body), "tagSet")
        .into_iter()
        .filter_map(|tag| {
            Some((
                child_text(tag, "key")?,
                child_text(tag, "value").unwrap_or_default(),
            ))
        })
        .collect()
}

/// The `DescribeInstances` body for the one instance `instance_id` names.
async fn described(case: &str, router: &MultiServiceRouter, instance_id: &str) -> String {
    ok(
        case,
        router,
        "DescribeInstances",
        &[param("InstanceId.1", instance_id)],
    )
    .await
}

/// One way an instance ends up holding no tags: the tags its launch assigned, and the
/// `DeleteTags` selectors that remove them.
struct Emptied {
    case: &'static str,
    launched_with: &'static [(&'static str, &'static str)],
    /// The `Tag.N.*` selectors of the `DeleteTags` call, as `(key, value)` where a `None`
    /// value is the bare-key form; an empty slice with tags launched means a `DeleteTags`
    /// naming no tag at all.
    removes: &'static [(&'static str, Option<&'static str>)],
    /// Whether a `DeleteTags` call is made at all.
    deletes: bool,
}

/// The ways an instance comes to hold no tags.
const EMPTIED: [Emptied; 5] = [
    Emptied {
        case: "nothing ever tagged it",
        launched_with: &[],
        removes: &[],
        deletes: false,
    },
    Emptied {
        case: "its only tag removed by key",
        launched_with: &[("Name", "only")],
        removes: &[("Name", None)],
        deletes: true,
    },
    Emptied {
        case: "its only tag removed by key and the value it holds",
        launched_with: &[("Name", "only")],
        removes: &[("Name", Some("only"))],
        deletes: true,
    },
    Emptied {
        case: "its last tag removed, two tags named at once",
        launched_with: &[("Name", "pair"), ("Tier", "web")],
        removes: &[("Name", None), ("Tier", Some("web"))],
        deletes: true,
    },
    Emptied {
        case: "every tag removed by a request naming no tag at all",
        launched_with: &[("Name", "trio"), ("Tier", "db"), ("Blank", "")],
        removes: &[],
        deletes: true,
    },
];

/// The rule: an instance that holds no tags is reported with no `tagSet` element, however it
/// came to hold none.
#[tokio::test]
async fn an_instance_with_no_tags_reports_no_tag_set() {
    for row in &EMPTIED {
        let case = row.case;
        let router = emulator();
        let (instance_id, launch_body) = launch(case, &router, row.launched_with).await;

        if row.deletes {
            let mut params = vec![param("ResourceId.1", &instance_id)];
            for (position, (key, value)) in row.removes.iter().enumerate() {
                params.push(param(&format!("Tag.{}.Key", position + 1), key));
                if let Some(value) = value.as_ref() {
                    params.push(param(&format!("Tag.{}.Value", position + 1), value));
                }
            }
            let _ = ok(case, &router, "DeleteTags", &params).await;
        } else {
            // The launch's OWN answer reports an instance too, so the rule reaches the
            // operation that minted it and not only the describe.
            assert!(
                !reports_a_tag_set(case, &launch_body),
                "case {case:?}: expected the launch to report no tagSet either, got \
                 {launch_body}"
            );
        }

        let body = described(case, &router, &instance_id).await;
        let tags = reported_tags(case, &body);
        assert!(
            tags.is_empty(),
            "case {case:?}: expected the instance to hold no tags, got {tags:?} in {body}"
        );
        assert!(
            !reports_a_tag_set(case, &body),
            "case {case:?}: expected no tagSet element at all, got one in {body}"
        );
    }
}

/// The other side of the rule: an instance that DOES hold tags reports them, as the items of a
/// `tagSet` element written exactly as before — on the launch's own answer and on the describe.
///
/// The rows differ in how many tags the instance carries and in the tags' values, because the
/// omission is about an empty list and nothing else.
#[tokio::test]
async fn an_instance_that_holds_tags_still_reports_them() {
    let rows: [(&str, &[(&str, &str)]); 3] = [
        ("one tag", &[("Name", "solo")]),
        ("two tags", &[("Name", "pair"), ("Tier", "web")]),
        (
            "three tags, one with an empty value",
            &[("Name", "trio"), ("Tier", "db"), ("Blank", "")],
        ),
    ];

    for (case, tags) in rows {
        let router = emulator();
        let (instance_id, launch_body) = launch(case, &router, tags).await;
        let expected: BTreeMap<String, String> = tags
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();

        for (reporter, body) in [
            ("RunInstances", launch_body),
            (
                "DescribeInstances",
                described(case, &router, &instance_id).await,
            ),
        ] {
            let reported = reported_tags(case, &body);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {reporter} to report every tag as an item of the \
                 tagSet, got {body}"
            );
            assert!(
                reports_a_tag_set(case, &body),
                "case {case:?}: expected {reporter} to report the tagSet that carries them, got \
                 {body}"
            );
        }
    }
}

/// Tagging an instance AFTER its last tag was removed brings the element back.
#[tokio::test]
async fn an_instance_tagged_again_reports_the_tag_set_again() {
    let case = "tagged again after its last tag went";
    let router = emulator();
    let (instance_id, _) = launch(case, &router, &[("Name", "first")]).await;

    let _ = ok(
        case,
        &router,
        "DeleteTags",
        &[param("ResourceId.1", &instance_id), param("Tag.1.Key", "Name")],
    )
    .await;
    let emptied = described(case, &router, &instance_id).await;
    assert!(
        !reports_a_tag_set(case, &emptied),
        "case {case:?}: expected no tagSet once the last tag went, got {emptied}"
    );

    let _ = ok(
        case,
        &router,
        "CreateTags",
        &tagging(&instance_id, &[("Name", "second")]),
    )
    .await;
    let retagged = described(case, &router, &instance_id).await;
    assert_eq!(
        reported_tags(case, &retagged),
        BTreeMap::from([("Name".to_string(), "second".to_string())]),
        "case {case:?}: expected the tag written after the removal, got {retagged}"
    );
    assert!(
        reports_a_tag_set(case, &retagged),
        "case {case:?}: expected the tagSet element that carries it, got {retagged}"
    );
}
