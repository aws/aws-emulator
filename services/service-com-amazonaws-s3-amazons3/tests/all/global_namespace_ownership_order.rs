// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ORDER `CreateBucket` resolves a name in the global namespace in:
//! whether the name is already held is settled before the location the create asks for is
//! judged against the endpoint it was sent to.
//!
//! The rule, from `CreateBucket`'s own documentation: "general purpose buckets exist in a
//! global namespace, which means that each bucket name must be unique across all Amazon Web
//! Services accounts in all the Amazon Web Services Regions within a partition". A name the
//! namespace already holds can therefore be minted in NO Region, so there is nothing left for
//! an endpoint's Region to be incompatible with: such a create is answered the condition the
//! model declares for a name in use — `BucketAlreadyExists` or `BucketAlreadyOwnedByYou`, both
//! `httpError` 409 (`smithy_query(query="operation",operation="CreateBucket")`) — whichever
//! Region's endpoint it was sent to and whatever location constraint it carried.
//!
//! That is what makes the idempotent create usable as the standard "is this bucket name mine?"
//! probe: a client asking through any endpoint is told that it owns the name rather than
//! something about the endpoint it asked through.
//!
//! The location rule itself is untouched for a name the namespace does NOT hold: a create of a
//! FREE name whose constraint the endpoint cannot place a bucket for keeps
//! `IllegalLocationConstraintException` ([`a_free_name_still_answers_the_endpoints_own_refusal`]),
//! and a refused create still writes nothing.
//!
//! Every constraint below is a value of `BucketLocationConstraint`
//! (`smithy_query(query="shape",shape="BucketLocationConstraint")`), where `us-east-1` is
//! deliberately absent — an absent constraint is the only way to ask for it — and `EU` is the
//! legacy alias for `eu-west-1`.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{create_bucket, head_bucket, router, send_in_region, Answer};

/// The sentence S3 answers a create of a name the caller already owns with, fixed text with
/// nothing of the request in it (Amazon S3 "Error responses", list of error codes; the same
/// text this crate's `DOCUMENTED_ERROR_MESSAGES` carries for the code).
const ALREADY_OWNED_MESSAGE: &str =
    "Your previous request to create the named bucket succeeded and you already own it.";

/// The sentence S3 answers a create of a name another owner holds with.
const ALREADY_EXISTS_MESSAGE: &str = "The requested bucket name is not available. The bucket \
                                      namespace is shared by all users of the system. Please \
                                      select a different name and try again.";

/// `PUT /<bucket>` sent to `endpoint_region`'s own endpoint, carrying `constraint` in its
/// `CreateBucketConfiguration` (and no document at all when it names none).
///
/// The harness's own `create_bucket` always addresses the endpoint of the Region its
/// constraint names; this suite is about the pair coming apart, so it spells the endpoint and
/// the constraint separately.
async fn create_through(
    router: &MultiServiceRouter,
    endpoint_region: &str,
    bucket: &str,
    constraint: Option<&str>,
) -> Answer {
    let body = match constraint {
        None => String::new(),
        Some(constraint) => format!(
            "<CreateBucketConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
             <LocationConstraint>{constraint}</LocationConstraint>\
             </CreateBucketConfiguration>"
        ),
    };
    send_in_region(
        router,
        endpoint_region,
        "PUT",
        &format!("/{bucket}"),
        &[],
        &body,
    )
    .await
}

/// One row: the case, the constraint the bucket was FIRST created with, the Region whose
/// endpoint the second create is sent to, the constraint that second create carries, and the
/// Region the bucket must still be in afterwards.
type ReuseThroughRow<'a> = (&'a str, Option<&'a str>, &'a str, Option<&'a str>, &'a str);

#[tokio::test]
async fn an_owned_name_answers_the_ownership_condition_through_any_endpoint() {
    let router = router();

    // The rows differ along what the rule generalises over: the Region the bucket lives in,
    // the Region whose endpoint the second create reaches, and the location that create names
    // (another Region, the endpoint's own Region, the legacy alias, and none at all) — in no
    // row do the three agree, which is exactly where the endpoint rule used to answer first.
    let rows: [ReuseThroughRow<'_>; 6] = [
        (
            "the endpoint's own Region, which is not the bucket's",
            Some("us-west-2"),
            "us-east-2",
            Some("us-east-2"),
            "us-west-2",
        ),
        (
            "a us-east-1 bucket probed through another Region's endpoint",
            None,
            "ap-northeast-3",
            Some("ap-northeast-3"),
            "us-east-1",
        ),
        (
            "no constraint at all, sent to an endpoint that is not us-east-1's",
            Some("us-west-2"),
            "eu-central-1",
            None,
            "us-west-2",
        ),
        (
            "the legacy EU alias named at an endpoint in another partition",
            Some("EU"),
            "us-gov-east-1",
            Some("EU"),
            "eu-west-1",
        ),
        (
            "a constraint naming neither the bucket's Region nor the endpoint's",
            Some("ap-southeast-7"),
            "us-west-1",
            Some("sa-east-1"),
            "ap-southeast-7",
        ),
        (
            "the bucket's own Region named at another Region's endpoint",
            Some("eu-west-3"),
            "us-east-2",
            Some("eu-west-3"),
            "eu-west-3",
        ),
    ];

    for (index, (case, first_constraint, endpoint_region, second_constraint, expected_region)) in
        rows.iter().enumerate()
    {
        let bucket = format!("ownership-order-{index}");

        let first = create_bucket(&router, &bucket, *first_constraint, None).await;
        assert_eq!(
            first.status, 200,
            "case {case:?}: the first create of {bucket:?} must succeed, got {} with body {:?}",
            first.status,
            String::from_utf8_lossy(&first.body)
        );

        let second = create_through(&router, endpoint_region, &bucket, *second_constraint).await;
        assert_eq!(
            (
                second.status,
                second.error_code(),
                second.error_message().as_str()
            ),
            (409, "BucketAlreadyOwnedByYou".to_string(), ALREADY_OWNED_MESSAGE),
            "case {case:?}: expected the ownership condition, got {:?} with body {:?}",
            (second.status, second.error_code(), second.error_message()),
            String::from_utf8_lossy(&second.body)
        );

        // Nothing was written: the bucket is still the one the first create made, in the
        // Region that create placed it in.
        let head = head_bucket(&router, &bucket).await;
        assert_eq!(
            head.status, 200,
            "case {case:?}: expected HTTP 200 from HeadBucket after the refused create, got {}",
            head.status
        );
        assert_eq!(
            head.header("x-amz-bucket-region").as_deref(),
            Some(*expected_region),
            "case {case:?}: expected the bucket to still be in {expected_region:?}, got {:?}",
            head.header("x-amz-bucket-region")
        );
    }
}

#[tokio::test]
async fn a_name_held_outside_the_account_answers_its_own_condition_through_any_endpoint() {
    // The other half of "the name is in use": a name the SHARED namespace holds outside this
    // account is held by nobody here, so the same ordering answers `BucketAlreadyExists`
    // rather than the ownership condition — through an endpoint whose Region the create's
    // constraint does not name either.
    let router = router();

    // Walked from the catalog itself, so a name added to it is covered without a row here;
    // each is paired with an endpoint and a constraint that do not agree.
    let held: &[&str] =
        service_com_amazonaws_s3_amazons3::state::shared_namespace::BUCKETS_HELD_OUTSIDE_THE_ACCOUNT;
    for (index, name) in held.iter().enumerate() {
        // Two endpoint/constraint pairs, alternating over the catalog: one naming another
        // Region than the endpoint's, one naming no location at all.
        let (endpoint_region, constraint) = match index % 2 {
            0 => ("us-east-2", Some("us-west-2")),
            _ => ("ap-south-1", None),
        };
        let refused = create_through(&router, endpoint_region, name, constraint).await;
        assert_eq!(
            (
                refused.status,
                refused.error_code(),
                refused.error_message().as_str()
            ),
            (409, "BucketAlreadyExists".to_string(), ALREADY_EXISTS_MESSAGE),
            "case {name:?} through {endpoint_region:?}: expected the taken-name condition, got \
             {:?} with body {:?}",
            (refused.status, refused.error_code(), refused.error_message()),
            String::from_utf8_lossy(&refused.body)
        );
    }
}

#[tokio::test]
async fn a_free_name_still_answers_the_endpoints_own_refusal() {
    // The location rule is unchanged for a name the namespace does not hold: an endpoint for
    // one Region cannot place a bucket in another, and says so — which is what keeps the
    // ownership answer above about ownership rather than about every create.
    let router = router();

    // (case, the endpoint's Region, the constraint the create names, the value its message
    // must carry — the request's own spelling, and "unspecified" for a create that names
    // none).
    let rows: [(&str, &str, Option<&str>, &str); 4] = [
        (
            "another published Region",
            "us-east-2",
            Some("us-west-2"),
            "us-west-2",
        ),
        (
            "the legacy alias of another Region",
            "us-east-2",
            Some("EU"),
            "EU",
        ),
        (
            "no constraint at all, which means us-east-1",
            "ap-south-1",
            None,
            "unspecified",
        ),
        (
            "a Region in another partition",
            "eu-central-1",
            Some("us-gov-east-1"),
            "us-gov-east-1",
        ),
    ];

    for (index, (case, endpoint_region, constraint, named)) in rows.iter().enumerate() {
        let bucket = format!("ownership-order-free-{index}");
        let refused = create_through(&router, endpoint_region, &bucket, *constraint).await;
        let expected = format!(
            "The {named} location constraint is incompatible for the region specific endpoint \
             this request was sent to."
        );
        assert_eq!(
            (
                refused.status,
                refused.error_code(),
                refused.error_message()
            ),
            (
                400,
                "IllegalLocationConstraintException".to_string(),
                expected.clone()
            ),
            "case {case:?}: expected the endpoint's own refusal, got {:?} with body {:?}",
            (refused.status, refused.error_code(), refused.error_message()),
            String::from_utf8_lossy(&refused.body)
        );

        // And it wrote nothing, so the name is still free for the request that is formed
        // right: the same create sent to the endpoint of the Region it names is served.
        let served = create_through(
            &router,
            &super::bucket_lifecycle::constraint_region(*constraint),
            &bucket,
            *constraint,
        )
        .await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: the create at the endpoint of its own Region must be served, got {} \
             with body {:?}",
            served.status,
            String::from_utf8_lossy(&served.body)
        );
    }
}
