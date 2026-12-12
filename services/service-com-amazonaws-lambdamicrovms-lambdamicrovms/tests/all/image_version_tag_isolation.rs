// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the tag set a MicroVM image VERSION carries, driven over the
//! same router the emulator boots.
//!
//! RULE: a version's `tags` are "Key-value pairs associated with the version"
//! (`smithy_query(query="operation", operation="GetMicrovmImageVersion")`), so they are
//! the pairs attached to THAT version and nothing else: the tag set the image resource
//! carries — the one a create accepts and the tagging operations maintain — is not the
//! tag set of any version of it, so every projection of a version nothing has tagged
//! reports NO `tags` member, however many pairs its image carries, while the
//! image-addressed operations keep reporting the image's own set.
//!
//! Each test states that rule and exercises it over a SET of inputs; the values any one
//! row happens to carry are examples, not the specification. The wire harness
//! (`emulator`, `call`, `image_body`, `poll_until`, …) is the one `microvm_lifecycle`
//! owns, the version read and the update are `base_image_release_as_of`'s, the version
//! listing is `image_version_listing`'s, the version delete is `image_version_deletion`'s
//! and the tagging calls are `resource_tagging`'s and `list_tags_read_path`'s.

use serde_json::{json, Value};
use service_com_amazonaws_lambdamicrovms_lambdamicrovms::state::{
    FIRST_IMAGE_VERSION, MAX_TAGS_PER_RESOURCE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::base_image_release_as_of::{
    get_version, poll_until_updatable, update_image, update_version_status,
};
use crate::image_version_deletion::{delete_version, poll_until_version_gone};
use crate::image_version_listing::list_versions;
use crate::list_tags_read_path::list_tags;
use crate::microvm_image_and_instance_paths::get_image;
use crate::microvm_lifecycle::{call, emulator, expected_image_arn, image_body};
use crate::resource_tagging::{numbered_tags, tag_map, tag_resource};

/// `POST /2025-09-09/microvm-images` with whatever `extra` adds, asserting the create.
async fn create_image(router: &MultiServiceRouter, case: &str, name: &str, extra: Value) -> Value {
    let (status, body) = call(
        router,
        "POST",
        "/2025-09-09/microvm-images",
        Some(image_body(name, extra)),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: creating {name:?} expected 201, got {status} {body}"
    );
    body
}

/// The rows the version listing of `identifier` reports, newest first.
async fn listed_rows(router: &MultiServiceRouter, case: &str, identifier: &str) -> Vec<Value> {
    let (status, body) = list_versions(router, identifier, "").await;
    assert_eq!(
        status, 200,
        "case {case:?}: the version listing of {identifier} got {status} {body}"
    );
    body["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: items is a list, got {body}"))
        .clone()
}

/// Assert that every projection of the version `image_version` of the image `identifier`
/// — its own read and its row in the version listing — reports no `tags` member.
async fn assert_version_reports_no_tags(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
    image_version: &str,
) {
    let (status, read) = get_version(router, identifier, image_version).await;
    assert_eq!(
        status, 200,
        "case {case:?}: reading version {image_version} expected 200, got {status} {read}"
    );
    assert!(
        read["tags"].is_null(),
        "case {case:?}: version {image_version} carries no tags, so its read reports no \
         tags member, got {:?}",
        read["tags"]
    );

    let rows = listed_rows(router, case, identifier).await;
    let row = rows
        .iter()
        .find(|row| row["imageVersion"] == json!(image_version))
        .unwrap_or_else(|| {
            panic!("case {case:?}: the listing holds a row for version {image_version}")
        });
    assert!(
        row["tags"].is_null(),
        "case {case:?}: the listing row for version {image_version} reports no tags \
         member, got {:?}",
        row["tags"]
    );
}

/// RULE: a version the create mints carries no tag set of its own, whatever tag set the
/// create attached to the IMAGE — so the version's read and its listing row report no
/// `tags` member while the image-addressed projections keep reporting the image's own
/// pairs.
#[tokio::test]
async fn a_created_version_reports_no_tags_whatever_its_image_carries() {
    let router = emulator();

    // Rows differ in the tag set the IMAGE carries, which is what the version is claimed
    // to inherit: none at all, the empty map, one pair, several pairs, and the most pairs
    // one resource may carry (`state::MAX_TAGS_PER_RESOURCE`).
    let rows: Vec<(&str, &str, Value, Value)> = vec![
        ("no tags member at all", "untagged", json!({}), json!({})),
        (
            "an empty tag map",
            "empty",
            json!({"tags": {}}),
            json!({}),
        ),
        (
            "one pair",
            "single",
            json!({"tags": {"team": "platform"}}),
            tag_map(&[("team", "platform")]),
        ),
        (
            "several pairs",
            "several",
            json!({"tags": {"team": "platform", "cost-centre": "1234"}}),
            tag_map(&[("team", "platform"), ("cost-centre", "1234")]),
        ),
        (
            "the most pairs a resource may carry",
            "capped",
            json!({"tags": numbered_tags(MAX_TAGS_PER_RESOURCE, "capped")}),
            numbered_tags(MAX_TAGS_PER_RESOURCE, "capped"),
        ),
    ];

    for (case, name, extra, image_tags) in rows {
        let created = create_image(&router, case, name, extra).await;
        let version = created["imageVersion"]
            .as_str()
            .unwrap_or(FIRST_IMAGE_VERSION)
            .to_string();

        // The image's own set is reported by the image-addressed operations, unchanged.
        let (status, image) = get_image(&router, name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: reading {name:?} back got {status} {image}"
        );
        assert_eq!(
            image["tags"], image_tags,
            "case {case:?}: the image read reports the image's tag set, got {:?}",
            image["tags"]
        );
        let (status, listed) = list_tags(&router, &expected_image_arn(name)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: listing {name:?}'s tags got {status} {listed}"
        );
        assert_eq!(
            listed["Tags"], image_tags,
            "case {case:?}: the tag listing reports the image's tag set, got {:?}",
            listed["Tags"]
        );

        // The version the create minted carries none of them.
        assert_version_reports_no_tags(&router, case, name, &version).await;
    }
}

/// RULE: the tag set of a version is its OWN, so neither the version an update mints nor
/// the one the create minted reports a `tags` member — before or after the image itself
/// is tagged — and the status publication that answers for a version projects the same
/// (empty) set the read does.
#[tokio::test]
async fn no_generation_of_an_image_inherits_the_image_s_tags() {
    let router = emulator();

    let case = "two generations of a tagged image";
    let name = "generations";
    let created = create_image(
        &router,
        case,
        name,
        json!({"tags": {"team": "platform", "tier": "gold"}}),
    )
    .await;
    let first = created["imageVersion"]
        .as_str()
        .unwrap_or(FIRST_IMAGE_VERSION)
        .to_string();

    // An update mints a FURTHER version, which is the second path a version record is
    // written by; it takes no `tags` input at all.
    poll_until_updatable(&router, name, case).await;
    let (status, updated) = update_image(&router, name, name, json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the update expected 200, got {status} {updated}"
    );
    let second = updated["imageVersion"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert_ne!(
        second, first,
        "case {case:?}: the update mints a further generation, got {updated}"
    );

    for version in [&first, &second] {
        assert_version_reports_no_tags(&router, case, name, version).await;
    }

    // Tagging the IMAGE adds pairs to the image resource, not to any version of it: the
    // taggable-resource ARNs this API accepts name an image
    // (`smithy_query(query="operation", operation="TagResource")`).
    let (status, tagged) = tag_resource(
        &router,
        &expected_image_arn(name),
        tag_map(&[("owner", "payments")]),
    )
    .await;
    assert_eq!(
        status, 204,
        "case {case:?}: tagging the image expected 204, got {status} {tagged}"
    );
    let (status, image) = get_image(&router, name).await;
    assert_eq!(
        status, 200,
        "case {case:?}: reading {name:?} back got {status} {image}"
    );
    assert_eq!(
        image["tags"],
        tag_map(&[
            ("team", "platform"),
            ("tier", "gold"),
            ("owner", "payments")
        ]),
        "case {case:?}: the image carries the pairs the tagging merged, got {:?}",
        image["tags"]
    );
    for version in [&first, &second] {
        assert_version_reports_no_tags(&router, case, name, version).await;
    }

    // The publication that answers for a version projects the same tag set its read does.
    poll_until_updatable(&router, name, case).await;
    let (status, published) = update_version_status(&router, name, &second, "ACTIVE").await;
    assert_eq!(
        status, 200,
        "case {case:?}: publishing version {second} expected 200, got {status} {published}"
    );
    assert!(
        published["tags"].is_null(),
        "case {case:?}: the publication reports the version's own (empty) tag set, got {:?}",
        published["tags"]
    );
}

/// RULE: the tag set a version projection reports is read off that version's record, so
/// the version an image still holds after a sibling version is deleted reports no `tags`
/// member either.
#[tokio::test]
async fn the_version_surviving_a_delete_reports_no_tags() {
    let router = emulator();

    let case = "the version left after a sibling is deleted";
    let name = "survivor";
    let created = create_image(
        &router,
        case,
        name,
        json!({"tags": {"team": "platform"}}),
    )
    .await;
    let first = created["imageVersion"]
        .as_str()
        .unwrap_or(FIRST_IMAGE_VERSION)
        .to_string();

    poll_until_updatable(&router, name, case).await;
    let (status, updated) = update_image(&router, name, name, json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the update expected 200, got {status} {updated}"
    );
    let second = updated["imageVersion"]
        .as_str()
        .unwrap_or_default()
        .to_string();

    let (status, deleted) = delete_version(&router, name, &first).await;
    assert_eq!(
        status, 200,
        "case {case:?}: deleting version {first} expected 200, got {status} {deleted}"
    );
    poll_until_version_gone(&router, case, name, &first).await;

    let rows = listed_rows(&router, case, name).await;
    assert_eq!(
        rows.len(),
        1,
        "case {case:?}: one version survives the delete, got {rows:?}"
    );
    assert_version_reports_no_tags(&router, case, name, &second).await;
}
