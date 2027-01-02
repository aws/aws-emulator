// SPDX-License-Identifier: CC0-1.0

//! The tag set of this service's one taggable resource, over its own `rpcv2Cbor` wire.
//!
//! Every assertion here goes through `MultiServiceRouter::dispatch`, so it exercises the
//! same path a real SDK client takes: routing, deserialization, boundary constraint
//! validation, the handler, and error rendering.
//!
//! The rules under test, each over a SET of inputs rather than one request:
//!
//! * a write of a tag set persists it on the resource the ARN names, and the reader
//!   reports back exactly the keys and values that were written, whatever their form;
//! * the set is keyed by `Key`: a key already present takes the new value in place, a key
//!   that is not is added, and every other key is left as it stands — so repeating a call
//!   changes nothing, which is what makes the write idempotent;
//! * the set the create staged and the set a later write extends are ONE set, and a
//!   resource carrying none reports `Tags` absent rather than empty;
//! * a tag set this service refuses on its own terms — a reserved key, a key repeated in
//!   the list — is refused with `ValidationException` and NONE of it is applied;
//! * an ARN naming no campaign of this store — another account, another catalog, an
//!   identifier of a form this service does not mint, a campaign that was deleted — is
//!   absent to a write and to a read alike;
//! * the set is bounded: a write that would push the resource past the bound is refused
//!   with `ServiceQuotaExceededException` and applies nothing, while one that only
//!   replaces a value at the bound still applies.
//!
//! The bound itself is read off the service's own state module rather than restated, so
//! the rows cannot drift from the modelled `TagList` length this emulator enforces.

use service_com_amazonaws_partnercentralmarketing_awspartnerdemandgenerator::ops::types::{
    ListTagsForResourceInput, ListTagsForResourceOutput, Tag, TagResourceInput,
    LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA, TAG_RESOURCE_INPUT_SCHEMA,
};
use service_com_amazonaws_partnercentralmarketing_awspartnerdemandgenerator::state;

use super::campaign_lifecycle::{
    assert_envelope, assert_refusal, create_input, created_id, effective_templates, expected_arn,
    Answer, Emulator, CATALOG, OTHER_CATALOG, REGION,
};

/// The wire error class of a refusal about the request's own members.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The wire error class of a resource this store does not hold.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The wire error class of a write that would take the resource past a bound.
const SERVICE_QUOTA_EXCEEDED: &str = "ServiceQuotaExceededException";

/// A `CampaignId` of the modelled form that nothing minted.
const UNMINTED_CAMPAIGN_ID: &str = "camp-0000000000000";

/// An account that is not this emulator's, as the 12 digits the ARN pattern admits.
const OTHER_ACCOUNT: &str = "210987654321";

/// One key-value pair, spelled once so a row reads as the tag it is.
fn tag_of(key: &str, value: &str) -> Tag {
    Tag {
        key: key.to_string(),
        value: value.to_string(),
    }
}

/// `TagResource`, as a call.
async fn write_tags(emulator: &Emulator, resource_arn: &str, tags: Vec<Tag>) -> Answer {
    emulator
        .call(
            "TagResource",
            TAG_RESOURCE_INPUT_SCHEMA,
            &TagResourceInput {
                resource_arn: resource_arn.to_string(),
                tags,
            },
        )
        .await
}

/// `ListTagsForResource`, as a call.
async fn read_tags(emulator: &Emulator, resource_arn: &str) -> Answer {
    emulator
        .call(
            "ListTagsForResource",
            LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
            &ListTagsForResourceInput {
                resource_arn: resource_arn.to_string(),
            },
        )
        .await
}

/// Apply `tags` and fail the case when the write is refused.
async fn applied(emulator: &Emulator, case: &str, resource_arn: &str, tags: Vec<Tag>) {
    let answered = write_tags(emulator, resource_arn, tags).await;
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: TagResource expected 200, got {} with body {}",
        answered.status,
        answered.render()
    );
    assert_envelope(case, &answered);
}

/// The tag set the reader reports for `resource_arn`, as key-value pairs ordered by key
/// so a case compares SETS rather than the order one happens to be stored in. Fails the
/// case when the read is refused or reports another resource's ARN.
async fn tag_set(emulator: &Emulator, case: &str, resource_arn: &str) -> Vec<(String, String)> {
    let answered = read_tags(emulator, resource_arn).await;
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: ListTagsForResource expected 200, got {} with body {}",
        answered.status,
        answered.render()
    );
    assert_envelope(case, &answered);
    let reported = answered.output::<ListTagsForResourceOutput>(case);
    assert_eq!(
        reported.resource_arn, resource_arn,
        "case {case:?}: expected the tags of {resource_arn}, got those of {:?}",
        reported.resource_arn
    );
    let mut pairs: Vec<(String, String)> = reported
        .tags
        .unwrap_or_default()
        .into_iter()
        .map(|tag| (tag.key, tag.value))
        .collect();
    pairs.sort();
    pairs
}

/// `tags` as the key-value pairs a read of them reports, for comparing against
/// [`tag_set`].
fn expected_set(tags: &[Tag]) -> Vec<(String, String)> {
    let mut pairs: Vec<(String, String)> = tags
        .iter()
        .map(|tag| (tag.key.clone(), tag.value.clone()))
        .collect();
    pairs.sort();
    pairs
}

/// A campaign of [`CATALOG`] to tag, answered as its id.
async fn campaign_id(emulator: &Emulator, case: &str, name: &str) -> String {
    let template = effective_templates()
        .first()
        .copied()
        .expect("the catalog carries a template a partner can see");
    created_id(emulator, case, &create_input(name, template.id)).await
}

/// RULE: a write of a tag set persists it, and the reader reports back exactly the keys
/// and values that were written.
///
/// The rows differ along what a tag is allowed to carry — how many tags, the character
/// classes `TagKey` and `TagValue` admit (`^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$`), the empty
/// value their lengths admit (`TagValue` is `0..256`), and each one's longest admissible
/// length (`TagKey` `1..128`, `TagValue` `0..256`) — read off
/// `smithy_query(query="shape",shape="Tag")`.
#[tokio::test]
async fn a_written_tag_set_is_reported_back_through_the_reader() {
    let emulator = Emulator::new();
    let longest_key: String = "k".repeat(128);
    let longest_value: String = "v".repeat(256);
    let cases: Vec<(&str, Vec<Tag>)> = vec![
        ("one tag", vec![tag_of("Owner", "demand-gen")]),
        (
            "several tags",
            vec![
                tag_of("Owner", "demand-gen"),
                tag_of("Environment", "test"),
                tag_of("CostCenter", "4711"),
            ],
        ),
        ("an empty value", vec![tag_of("Reviewed", "")]),
        (
            "every punctuation class a key and a value admit",
            vec![tag_of("cost.center:team/unit=1+2-3@aws", "a_b.c:d/e=f+g-h@i")],
        ),
        (
            "letters, spaces and numbers outside ASCII",
            vec![tag_of("Équipe propriétaire", "café ２")],
        ),
        (
            "the longest admissible key and value",
            vec![tag_of(&longest_key, &longest_value)],
        ),
    ];

    for (case, tags) in cases {
        let id = campaign_id(&emulator, case, "tagged at rest").await;
        let arn = expected_arn(CATALOG, &id);
        assert_eq!(
            tag_set(&emulator, case, &arn).await,
            Vec::new(),
            "case {case:?}: a campaign created without tags must report none"
        );
        applied(&emulator, case, &arn, tags.clone()).await;
        assert_eq!(
            tag_set(&emulator, case, &arn).await,
            expected_set(&tags),
            "case {case:?}: the reader must report the tags the write persisted"
        );
    }
}

/// RULE: the tag set is keyed by `Key` — a key already present takes the new value in
/// place, a key that is not is added, and every other key is left as it stands — so
/// repeating a write changes nothing.
///
/// One campaign, walked through a sequence of writes: each row is the set to apply and
/// the whole set the resource carries afterwards.
#[tokio::test]
async fn a_tag_set_merges_by_key_and_repeats_without_change() {
    let emulator = Emulator::new();
    let case = "merging by key";
    let id = campaign_id(&emulator, case, "tagged repeatedly").await;
    let arn = expected_arn(CATALOG, &id);

    let steps: Vec<(&str, Vec<Tag>, Vec<Tag>)> = vec![
        (
            "the first write",
            vec![tag_of("Owner", "demand-gen")],
            vec![tag_of("Owner", "demand-gen")],
        ),
        (
            "the same tag again",
            vec![tag_of("Owner", "demand-gen")],
            vec![tag_of("Owner", "demand-gen")],
        ),
        (
            "a new value for a key already present",
            vec![tag_of("Owner", "field-marketing")],
            vec![tag_of("Owner", "field-marketing")],
        ),
        (
            "a key that is not present yet",
            vec![tag_of("Environment", "test")],
            vec![tag_of("Owner", "field-marketing"), tag_of("Environment", "test")],
        ),
        (
            "a write replacing one key and adding two",
            vec![
                tag_of("Owner", "partner-ops"),
                tag_of("CostCenter", "4711"),
                tag_of("Reviewed", ""),
            ],
            vec![
                tag_of("Owner", "partner-ops"),
                tag_of("Environment", "test"),
                tag_of("CostCenter", "4711"),
                tag_of("Reviewed", ""),
            ],
        ),
    ];

    for (step, write, expected) in steps {
        applied(&emulator, step, &arn, write).await;
        assert_eq!(
            tag_set(&emulator, step, &arn).await,
            expected_set(&expected),
            "case {step:?}: expected the merged set the write leaves behind"
        );
    }
}

/// RULE: the tags staged at create and the tags a later write applies are ONE set, and a
/// resource carrying none reports `Tags` absent rather than empty.
#[tokio::test]
async fn create_tags_are_the_set_a_later_write_extends() {
    let emulator = Emulator::new();
    let case = "a campaign tagged at create";
    let template = effective_templates()
        .first()
        .copied()
        .expect("the catalog carries a template a partner can see");
    let staged = vec![tag_of("Owner", "demand-gen"), tag_of("Environment", "test")];
    let mut input = create_input("tagged at create", template.id);
    input.tags = Some(staged.clone());
    let id = created_id(&emulator, case, &input).await;
    let arn = expected_arn(CATALOG, &id);

    assert_eq!(
        tag_set(&emulator, case, &arn).await,
        expected_set(&staged),
        "case {case:?}: the reader must report the tags the create staged"
    );

    applied(
        &emulator,
        case,
        &arn,
        vec![tag_of("Environment", "prod"), tag_of("CostCenter", "4711")],
    )
    .await;
    assert_eq!(
        tag_set(&emulator, case, &arn).await,
        expected_set(&[
            tag_of("Owner", "demand-gen"),
            tag_of("Environment", "prod"),
            tag_of("CostCenter", "4711"),
        ]),
        "case {case:?}: a write must merge into the set the create staged"
    );

    // Absent rather than empty: a campaign carrying no tag reports no `Tags` member at
    // all, which is what the untagged reads of this suite compare against.
    let untagged = campaign_id(&emulator, case, "never tagged").await;
    let answered = read_tags(&emulator, &expected_arn(CATALOG, &untagged)).await;
    let reported = answered.output::<ListTagsForResourceOutput>(case);
    assert!(
        reported.tags.is_none(),
        "case {case:?}: expected no Tags member for an untagged resource, got {:?}",
        reported.tags
    );
}

/// RULE: a tag set this service refuses on its own terms is refused with
/// `ValidationException` and NONE of it is applied.
///
/// The rules are the tag SET's, as `CreateCampaign$Tags` states them: a key beginning
/// `aws:` in any case is reserved, and a key repeated in the list is refused.
#[tokio::test]
async fn a_refused_tag_set_is_not_applied() {
    let emulator = Emulator::new();
    let case = "refusing a tag set";
    let id = campaign_id(&emulator, case, "tagged with a bad set").await;
    let arn = expected_arn(CATALOG, &id);
    let standing = vec![tag_of("Owner", "demand-gen")];
    applied(&emulator, case, &arn, standing.clone()).await;

    let cases: Vec<(&str, Vec<Tag>, String)> = vec![
        (
            "a key reserved for AWS",
            vec![tag_of("aws:created-by", "partner")],
            "The tag key aws:created-by is reserved for AWS use: a key beginning with \
             \"aws:\" cannot be applied."
                .to_string(),
        ),
        (
            "the reserved prefix in upper case",
            vec![tag_of("AWS:CreatedBy", "partner")],
            "The tag key AWS:CreatedBy is reserved for AWS use: a key beginning with \
             \"aws:\" cannot be applied."
                .to_string(),
        ),
        (
            "a reserved key beside an admissible one",
            vec![tag_of("Environment", "test"), tag_of("Aws:managed", "true")],
            "The tag key Aws:managed is reserved for AWS use: a key beginning with \
             \"aws:\" cannot be applied."
                .to_string(),
        ),
        (
            "a key repeated in the list",
            vec![tag_of("Environment", "test"), tag_of("Environment", "prod")],
            "The tag key Environment appears more than once in Tags.".to_string(),
        ),
    ];

    for (case, tags, message) in cases {
        let answered = write_tags(&emulator, &arn, tags).await;
        assert_refusal(case, &answered, 400, VALIDATION_EXCEPTION, &message);
        assert_eq!(
            tag_set(&emulator, case, &arn).await,
            expected_set(&standing),
            "case {case:?}: a refused write must apply none of its tags"
        );
    }
}

/// RULE: an ARN naming no campaign of this store is absent — to a write and to a read
/// alike — and nothing is written for the refusal.
///
/// Every row satisfies the modelled `TaggableResourceArn` pattern, so what it is refused
/// for is the resource it names rather than the form it is written in.
#[tokio::test]
async fn an_arn_naming_no_campaign_is_absent() {
    let emulator = Emulator::new();
    let case = "an absent resource";
    let live = campaign_id(&emulator, case, "the one that exists").await;
    let live_arn = expected_arn(CATALOG, &live);
    let standing = vec![tag_of("Owner", "demand-gen")];
    applied(&emulator, case, &live_arn, standing.clone()).await;

    // A campaign that existed and was deleted: "its tags are removed with it", so its ARN
    // names nothing afterwards.
    let deleted = campaign_id(&emulator, case, "the one that was deleted").await;
    let deleted_arn = expected_arn(CATALOG, &deleted);
    applied(&emulator, case, &deleted_arn, vec![tag_of("Owner", "gone")]).await;
    let removed = emulator.delete(CATALOG, &deleted).await;
    assert_eq!(
        removed.status,
        200,
        "case {case:?}: DeleteCampaign expected 200, got {} with body {}",
        removed.status,
        removed.render()
    );

    let account = engine::EMULATOR_ACCOUNT_ID;
    let cases: Vec<(&str, String)> = vec![
        (
            "a campaign this store never minted",
            expected_arn(CATALOG, UNMINTED_CAMPAIGN_ID),
        ),
        (
            "an identifier of a form this service does not mint",
            expected_arn(CATALOG, "campaign.one"),
        ),
        (
            "a live campaign reached through the other catalog",
            expected_arn(OTHER_CATALOG, &live),
        ),
        (
            "a live campaign reached through another account",
            format!("arn:aws:partnercentral:{REGION}:{OTHER_ACCOUNT}:catalog/{CATALOG}/campaign/{live}"),
        ),
        (
            "a catalog this store holds nothing for",
            format!("arn:aws:partnercentral:{REGION}:{account}:catalog/Other/campaign/{live}"),
        ),
        ("a campaign that was deleted", deleted_arn.clone()),
    ];

    for (case, resource_arn) in cases {
        let message = format!("Campaign {resource_arn} does not exist.");
        let written = write_tags(&emulator, &resource_arn, vec![tag_of("Owner", "nobody")]).await;
        assert_refusal(case, &written, 404, RESOURCE_NOT_FOUND, &message);
        let read = read_tags(&emulator, &resource_arn).await;
        assert_refusal(case, &read, 404, RESOURCE_NOT_FOUND, &message);
        assert_eq!(
            tag_set(&emulator, case, &live_arn).await,
            expected_set(&standing),
            "case {case:?}: a write to an absent resource must leave every other \
             resource's tags as they stand"
        );
    }
}

/// RULE: the tag set is bounded — a write that would push the resource past the bound is
/// refused with `ServiceQuotaExceededException` and applies nothing, while a write that
/// only replaces values at the bound still applies.
#[tokio::test]
async fn a_tag_set_is_bounded() {
    let emulator = Emulator::new();
    let case = "a resource at the bound";
    let bound = state::MAX_TAGS_PER_RESOURCE;
    let id = campaign_id(&emulator, case, "tagged to the bound").await;
    let arn = expected_arn(CATALOG, &id);

    let full: Vec<Tag> = (0..bound)
        .map(|index| tag_of(&format!("key-{index:04}"), "first"))
        .collect();
    applied(&emulator, case, &arn, full.clone()).await;
    assert_eq!(
        tag_set(&emulator, case, &arn).await.len(),
        bound,
        "case {case:?}: expected the resource to carry {bound} tags"
    );

    // Replacing values at the bound adds no key, so it is not over it.
    let replaced: Vec<Tag> = full
        .iter()
        .map(|tag| tag_of(&tag.key, "second"))
        .collect();
    applied(&emulator, case, &arn, replaced.clone()).await;
    assert_eq!(
        tag_set(&emulator, case, &arn).await,
        expected_set(&replaced),
        "case {case:?}: a write replacing values at the bound must apply"
    );

    // One more KEY is one too many, whether it comes alone or beside keys the resource
    // already carries.
    let over: Vec<(&str, Vec<Tag>)> = vec![
        ("one key past the bound", vec![tag_of("key-overflow", "third")]),
        (
            "a new key beside a replacement",
            vec![tag_of("key-0000", "third"), tag_of("key-also-new", "third")],
        ),
    ];
    let message = format!("Campaign {id} cannot carry more than {bound} tags.");
    for (case, tags) in over {
        let answered = write_tags(&emulator, &arn, tags).await;
        assert_refusal(case, &answered, 402, SERVICE_QUOTA_EXCEEDED, &message);
        assert_eq!(
            tag_set(&emulator, case, &arn).await,
            expected_set(&replaced),
            "case {case:?}: a write over the bound must apply none of its tags"
        );
    }
}

/// RULE: a tag set belongs to the resource its ARN names, so a write to one campaign is
/// not visible on another.
#[tokio::test]
async fn a_tag_set_belongs_to_one_campaign() {
    let emulator = Emulator::new();
    let case = "two campaigns";
    let first = campaign_id(&emulator, case, "the first").await;
    let second = campaign_id(&emulator, case, "the second").await;
    let first_arn = expected_arn(CATALOG, &first);
    let second_arn = expected_arn(CATALOG, &second);

    let first_tags = vec![tag_of("Owner", "demand-gen")];
    let second_tags = vec![tag_of("Owner", "field-marketing"), tag_of("Region", "emea")];
    applied(&emulator, case, &first_arn, first_tags.clone()).await;
    applied(&emulator, case, &second_arn, second_tags.clone()).await;

    assert_eq!(
        tag_set(&emulator, case, &first_arn).await,
        expected_set(&first_tags),
        "case {case:?}: the first campaign must carry only its own tags"
    );
    assert_eq!(
        tag_set(&emulator, case, &second_arn).await,
        expected_set(&second_tags),
        "case {case:?}: the second campaign must carry only its own tags"
    );
}
