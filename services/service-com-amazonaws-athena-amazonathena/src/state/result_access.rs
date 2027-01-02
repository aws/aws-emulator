// SPDX-License-Identifier: CC0-1.0

//! The results LOCATION a submission resolved: whether this account has it, and whether the
//! caller may write a query's results there.
//!
//! Athena "stores query results and metadata information for each query that runs in a query
//! result location that you can specify", and that location is a bucket of the CALLER's own
//! account rather than storage this service owns. Five things follow:
//!
//! 1. **The location has to be an Amazon S3 path.** Results are written as Amazon S3
//!    objects, so Athena validates the resolved location before it queues the query and
//!    refuses one that names no `s3://` path at all
//!    ([`OUTPUT_LOCATION_NOT_AN_S3_PATH`]) — a submission naming such a location mints no
//!    execution either.
//! 2. **The bucket has to be there, or be one Athena can put there.** Athena verifies the
//!    resolved location before it accepts the submission, and answers
//!    `InvalidRequestException` only for a bucket it can neither verify nor create
//!    ([`unverifiable_output_bucket`]) — so a submission naming such a location mints no
//!    execution at all. Verification has two halves, and
//!    [`verified_output_bucket`] serves both against the one object store this
//!    emulator has: a name the account already holds is verified as it stands, and a name
//!    NOBODY holds is CREATED in the account and the submission goes on, which is what the
//!    "/create" half of that sentence says Athena does. Only a bucket of that name held
//!    outside this account — Amazon S3's namespace is shared, so such a name can be neither
//!    adopted nor created — is the refusal.
//! 3. **The CALLER has to be allowed to verify it.** That verification is an Amazon S3 call
//!    Athena makes with the CALLER's own identity, exactly as the catalog reads and the
//!    result write are, so a caller whose permissions do not cover Amazon S3's own read of
//!    WHERE THAT BUCKET RESIDES ([`verification_refusal`]) has nothing Athena could verify
//!    the location with: the submission is refused with the same sentence every failed
//!    verification answers ([`unverifiable_output_bucket`]), before any bucket is claimed for
//!    the account and before any execution is minted. That call is made over an encrypted
//!    transport like every other this emulator serves, so a destination whose policy denies
//!    UNENCRYPTED access denies nothing here ([`verification_refusal`]).
//! 4. **The caller has to be allowed to write it.** The object write is made with the
//!    CALLER's permissions, so it is decided by exactly the two documents Amazon S3 would
//!    decide it by: the identity-based policies in force on the caller, and the bucket's own
//!    policy ([`super::authorization::performed_for_caller_refused`]) — judged against the
//!    REQUEST this write really makes, whose server-side-encryption headers are the ones the
//!    resolved result configuration asks for ([`write_conditions`]). A write the policies
//!    in force refuse is a write that does not happen, so the execution settles FAILED
//!    carrying that refusal ([`result_write_denied_reason`]) and the location is left as it was —
//!    rather than reporting a success whose results were never persisted.
//! 5. **The bucket has to be owned by the account the submission expects.** A submission may
//!    name the account it expects to own the destination, and Athena makes its Amazon S3
//!    calls under that expectation ([`expected_owner_refusal`]): a destination owned by
//!    anyone else is a write Amazon S3 refuses, so the execution settles FAILED carrying
//!    that refusal and writes nothing — which is the whole point of a guard against writing
//!    results into a bucket another account has taken over.
//!
//! The action and the ARN are Amazon S3's own, named from that service's crate rather than
//! spelled again here, so a statement that covers one of its object writes covers this one.

use ::service_com_amazonaws_s3_amazons3::service as s3_service;
use ::service_com_amazonaws_s3_amazons3::state as s3_state;

use super::catalog_sql::data::parse_s3_uri;

/// The IAM action one result object is written under, which is Amazon S3's own action for an
/// object write.
pub const RESULT_OBJECT_WRITE_ACTION: &str =
    ::service_com_amazonaws_s3_amazons3::service::request_authorization::PUT_OBJECT_ACTION;

/// The IAM action the results BUCKET is verified under, which is Amazon S3's own action for
/// reading where a bucket resides.
///
/// Athena verifies the query-results location before the query runs, and what it asks Amazon
/// S3 is where that bucket is — the call "Returns the Region the bucket resides in"
/// (`GetBucketLocation`) — so the permission a caller needs for the verification is that
/// call's own, named from the object store's crate rather than spelled again here.
pub const OUTPUT_BUCKET_VERIFY_ACTION: &str = s3_state::GET_BUCKET_LOCATION_ACTION;

/// The bucket a resolved output location names, or `None` for a location that names no
/// Amazon S3 path at all.
///
/// Read through the one parser this crate reads an `s3://` location with, so the bucket a
/// submission is verified against and the bucket its results are written into are read out
/// of that location the same way.
pub fn output_bucket(location: &str) -> Option<String> {
    parse_s3_uri(location)
        .map(|(bucket, _)| bucket)
        .filter(|bucket| !bucket.is_empty())
}

/// The refusal `StartQueryExecution` answers a submission whose resolved result location is
/// no Amazon S3 path at all with.
///
/// WHOLLY FIXED text: it interpolates nothing from the request — not the location, not the
/// member it arrived in. RECORDED behaviour, and the rule
/// `ResultConfiguration$OutputLocation` states ("The location in Amazon S3 where your query
/// and calculation results are stored, such as `s3://path/to/query/bucket/`"): results are
/// written as Amazon S3 objects, so a location naming no such path is a submission Athena
/// refuses before it queues the query rather than one it accepts and can never write.
pub const OUTPUT_LOCATION_NOT_AN_S3_PATH: &str = "outputLocation is not a valid S3 path.";

/// Whether `location` names an Amazon S3 path at all: the scheme Amazon S3 addresses an
/// object by, over a bucket.
///
/// Read through the one parser this crate reads an `s3://` location with
/// ([`output_bucket`]), and of the location exactly as it arrived, so what counts as a path
/// here is what counts as one everywhere this crate resolves a location — a location this
/// says names a path is one the bucket verification beside it reads the same bucket out of.
pub fn names_an_s3_path(location: &str) -> bool {
    output_bucket(location).is_some()
}

/// VERIFY the bucket `bucket` a resolved output location names as a destination of this
/// account, CREATING it there when the name is unclaimed, and report why it is neither —
/// `None` for a destination the submission may go on with.
///
/// The two halves of "verify/create", against the one object store this emulator has:
///
/// * a name this account already holds is verified as it stands, whoever in the account put
///   the bucket there, and nothing is written;
/// * a name NOBODY holds is claimed for the account — the bucket is created in `region`,
///   exactly as the account's own `CreateBucket` would record it, so the results of this
///   submission land in a bucket that really exists and every later reader of that bucket
///   serves it;
/// * a name held OUTSIDE this account is the refusal: Amazon S3's bucket namespace "is
///   shared by all users of the system", so such a name can be neither adopted nor created,
///   which is the one case this account can do nothing about. WHICH names those are is the
///   object store's own answer rather than a reading taken here — a bucket it holds that is
///   AWS's own, and a name it answers as taken while holding no bucket of that name, which
///   is a name another account holds (`s3_state::shared_namespace`).
///
/// A name Amazon S3 holds no bucket under at all (`service_common::s3_bucket_name`, the one
/// reading of the published naming rules in this workspace) is the refusal too: there is no
/// bucket to create under it, so the destination can never be written.
///
/// `None` for an engine carrying no object store at all: nothing about the destination can
/// be verified or created there, and a submission is not refused for what this emulator
/// cannot see.
pub fn verified_output_bucket<Eng: Send + Sync + 'static>(
    engine: &Eng,
    bucket: &str,
    region: &str,
) -> Option<String> {
    let state = s3_state::service_state(engine)?;
    let mut store = state.lock();
    match store.bucket(bucket) {
        // Held by this account: a bucket a caller's own `CreateBucket` put there, or one
        // another emulated service provisioned as the data plane of a resource of this
        // account. Either way the destination is there and the account's to write.
        Some(held) if !held.is_aws_published() => return None,
        // Held, but not by this account: a bucket AWS itself publishes is AWS's own, so the
        // account can neither adopt it nor mint a second bucket of that name.
        Some(_) => return Some(unverifiable_output_bucket(bucket)),
        None => {}
    }
    if !::service_common::s3_bucket_name::is_well_formed(bucket) {
        return Some(unverifiable_output_bucket(bucket));
    }
    match store.create_bucket(bucket, region) {
        s3_state::BucketCreation::Created => None,
        // The object store would not take the name: it is held in the shared namespace by
        // another account, or the account is at its bucket quota. Either way this submission
        // has no destination to write, so it is refused and no execution is minted — which
        // is the only outcome the "verify" and the "create" half have both failed at.
        _ => Some(unverifiable_output_bucket(bucket)),
    }
}

/// The refusal `StartQueryExecution` answers a submission whose resolved output location
/// names a bucket this account can neither verify nor create with
/// ([`verified_output_bucket`] decides which names those are).
///
/// FIXED text around the bucket, which is the only part that comes from the request: the
/// bucket that location named.
pub fn unverifiable_output_bucket(bucket: &str) -> String {
    format!("Unable to verify/create output bucket {bucket}")
}

/// Why the CALLER may not have the results bucket `bucket` verified, or `None` when the
/// policies in force permit that verification.
///
/// Athena verifies (or creates) the query-results location before the query runs and makes
/// that Amazon S3 call with the CALLER's own identity, exactly as it reaches the Data Catalog
/// ([`super::catalog_authorization`]) and saves the results ([`write_refusal`]) with it. So
/// the verification is decided by the two documents Amazon S3 would decide that call by: the
/// identity-based documents in force on the caller, and the policy the bucket carries, which
/// is what "in a bucket's home Region, calls to the `GetBucketLocation` operation are governed
/// by the bucket's policy" says about the second half. A verification the policies refuse is a
/// verification that did not happen, so the submission is refused rather than accepted — and
/// it is refused BEFORE the bucket is claimed, so a caller who may not verify a name leaves
/// the object store exactly as it was.
///
/// The SENTENCE is the one every failed verification answers
/// ([`unverifiable_output_bucket`]), whichever half refused it: what Athena can state is that
/// it could not verify or create that bucket — it learns nothing else from a call it was not
/// allowed to make — so, unlike the result write, the two halves are not worded apart here.
///
/// The call carries no request member a policy is written over, but it does answer the one key
/// every request answers: the TRANSPORT. This emulator serves every endpoint over TLS and that
/// call is no exception, so the key saying whether a request was sent using SSL carries `true`
/// for it ([`s3_service::authorization::performed_call_conditions`]) and a clause over that key
/// is decided against that value — which is what leaves the guardrail a destination bucket
/// routinely carries, a `Deny` whenever the transport is NOT encrypted, out of this decision
/// instead of refusing every verification. A clause over any OTHER key leaves its statement
/// undecided, which grants nothing and denies nothing.
///
/// `None` for an engine carrying no object store at all, for the reason
/// [`verified_output_bucket`] reports nothing there: a submission is not refused for what this
/// emulator cannot see.
pub fn verification_refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    bucket: &str,
) -> Option<String> {
    // The document is CLONED out from under the object store's guard, so the decision below
    // is taken with no lock of either service held. A name the store holds no bucket under
    // carries no policy, and the submission is decided by the caller's own documents alone.
    let policy = {
        let state = s3_state::service_state(engine)?;
        let store = state.lock();
        store.bucket(bucket).and_then(|held| held.policy.clone())
    };
    super::authorization::performed_for_caller_refused(
        engine,
        ctx,
        policy.as_deref(),
        &super::authorization::PerformedCall {
            action: OUTPUT_BUCKET_VERIFY_ACTION,
            resource: &s3_state::bucket_arn(bucket),
            conditions: &s3_service::authorization::performed_call_conditions(),
            published: s3_service::authorization::PERFORMED_CALL_CONDITION_KEYS,
        },
    )
    .map(|_| unverifiable_output_bucket(bucket))
}

/// Why the account a submission EXPECTS to own its output bucket is not the account that
/// owns it, or `None` when the submission names the owner or names no account at all.
///
/// `ResultConfiguration$ExpectedBucketOwner` documents the rule: "The Amazon Web Services
/// account ID that you expect to be the owner of the Amazon S3 bucket specified by
/// `ResultConfiguration$OutputLocation`. If set, Athena uses the value for
/// `ExpectedBucketOwner` when it makes Amazon S3 calls to your specified output location. If
/// the `ExpectedBucketOwner` Amazon Web Services account ID does not match the actual owner
/// of the Amazon S3 bucket, the call fails with a permissions error." So the write Athena
/// would make is refused, the query settles FAILED carrying that refusal, and nothing is
/// written at the location. This emulator serves ONE account, so that account owns every
/// bucket it holds and any other id names an owner no bucket here has — the same reading the
/// object store itself applies to the header this member becomes
/// (`s3_state`'s own expected-owner guard).
///
/// The sentence is Athena's own for a write made under an expectation about the
/// destination's owner that the destination does not meet ([`result_write_denied_reason`]).
pub fn expected_owner_refusal(expected: Option<&str>, uri: &str) -> Option<String> {
    let expected = expected?.trim();
    if expected.is_empty() || expected == ::engine::emulator_account_id() {
        return None;
    }
    Some(result_write_denied_reason(uri))
}

/// The `StateChangeReason` an execution settles FAILED with when Amazon S3 refused Athena's
/// write of its results to `uri`, because the CALLER's own permissions do not cover it: fixed
/// text and the object the write addressed.
///
/// RECORDED behaviour: `QueryExecutionStatus$StateChangeReason` is "further detail about the
/// status of the query" and the model fixes no string. What Athena states for a result write
/// its caller is not allowed to make is this lead-in and the url the write addressed, with
/// nothing after it: the principal asked for a write it holds no permission for, which is a
/// fact about the LOCATION the submission named rather than about the destination's answer.
///
/// A refusal by the DESTINATION itself is a different condition and Athena words it
/// differently ([`result_write_denied_reason`]): there the write Athena made came back denied
/// by the bucket, and that answer does not tell apart the conditions the bucket could have
/// denied it for.
///
/// The only part that comes from the request and the state is that url: the bucket and prefix
/// the submission's output location resolved, and the object this execution's own id names
/// under them.
pub fn caller_write_denied_reason(uri: &str) -> String {
    format!("Access denied when writing to location: {uri}")
}

/// The `StateChangeReason` an execution settles FAILED with when Amazon S3 refused Athena's
/// write of its results to `uri` for a condition of the DESTINATION: fixed text around that
/// object.
///
/// ONE sentence for that whole class, whatever about the destination refused the write — the
/// policy the destination bucket carries ([`write_refusal`]) or an expectation about its owner
/// the destination does not meet ([`expected_owner_refusal`]). RECORDED behaviour:
/// `QueryExecutionStatus$StateChangeReason` is "further detail about the status of the query"
/// and the model fixes no string, and what Athena states for such a denied result write is this
/// lead-in, the url the write addressed, and the three remediation sentences naming what the
/// caller has to check — the bucket's permissions, the expected bucket owner, and the key the
/// results are encrypted under. It cannot say WHICH of the three it was, because the write it
/// made came back denied and nothing in that answer tells it apart, which is why one wording
/// covers every condition of the destination that denies it.
///
/// The only part that comes from the request and the state is that url: the bucket and prefix
/// the submission's output location resolved, and the object this execution's own id names
/// under them.
pub fn result_write_denied_reason(uri: &str) -> String {
    format!(
        "Access denied when writing output to url: {uri} . Please ensure you are allowed to \
         access the S3 bucket. If specifying an expected bucket owner, confirm the bucket is \
         owned by the expected account. If you are encrypting query results with KMS key, \
         please ensure you are allowed to access your KMS key"
    )
}

/// Why the caller may not write the result object `uri` names, or `None` when the policies in
/// force permit it.
///
/// The decision is taken on the OBJECT the run would write, against the identity-based
/// documents in force on the caller and the policy the destination bucket carries, both read
/// at the instant of the call — so a policy just put decides immediately and one just
/// deleted stops deciding immediately. A location that names no object store path is decided
/// by nothing here: there is no bucket whose policy could speak about it.
///
/// WHICH half refused decides the wording, because the two are different conditions: a write
/// the CALLER's own permissions do not cover is worded as the location it could not write
/// ([`caller_write_denied_reason`]), while one the DESTINATION's own policy denies is worded as
/// the denied write Athena made ([`result_write_denied_reason`]).
///
/// `encryption` is the server-side encryption this execution's resolved result configuration
/// settled on ([`super::query_results::resolved_encryption`]), which is what Athena's own
/// object write ASKS FOR: the write carries the encryption request headers that configuration
/// implies, so the bucket's policy is decided against those headers'
/// condition keys ([`write_conditions`]) and a policy that admits only encrypted writes admits
/// this one.
pub fn write_refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    uri: &str,
    encryption: &super::query_results::ResultEncryption,
) -> Option<String> {
    let (bucket, key) = parse_s3_uri(uri).filter(|(_, key)| !key.is_empty())?;
    // The document is CLONED out from under the object store's guard, so the decision below
    // is taken with no lock of either service held.
    let policy = {
        let state = s3_state::service_state(engine)?;
        let store = state.lock();
        store.bucket(&bucket).and_then(|held| held.policy.clone())
    };
    super::authorization::performed_for_caller_refused(
        engine,
        ctx,
        policy.as_deref(),
        &super::authorization::PerformedCall {
            action: RESULT_OBJECT_WRITE_ACTION,
            resource: &s3_state::object_arn(&bucket, &key),
            conditions: &write_conditions(encryption),
            published: s3_service::authorization::OBJECT_WRITE_CONDITION_KEYS,
        },
    )
    .map(|half| match half {
        super::authorization::RefusedHalf::Caller => caller_write_denied_reason(uri),
        super::authorization::RefusedHalf::Destination => result_write_denied_reason(uri),
    })
}

/// The condition keys Athena's own write of a result object carries, for a write under
/// `encryption`.
///
/// Athena writes a query's results as an Amazon S3 object, and the encryption the resolved
/// result configuration asks for travels on that write as the server-side-encryption REQUEST
/// HEADERS Amazon S3 takes it in — so the keys those headers answer carry the values this
/// write really sends. They are named through the object store's own reading of an object
/// write's condition context (`s3_service::authorization::ObjectWriteContext`), so the key
/// names a policy is written over and the ones this decision supplies can never be spelled
/// differently, and a write asking for NO server-side encryption of its own supplies none of
/// them — which is exactly what makes a policy requiring the header refuse it.
fn write_conditions(encryption: &super::query_results::ResultEncryption) -> Vec<(String, String)> {
    s3_service::authorization::ObjectWriteContext {
        server_side_encryption: encryption
            .as_ref()
            .and_then(|asked| asked.sse_algorithm.as_deref()),
        kms_key_id: encryption
            .as_ref()
            .and_then(|asked| asked.kms_key_id.as_deref()),
        ..Default::default()
    }
    .conditions()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::service_common::iam_authorization::{self as iam, Decision};

    /// A bucket policy that DENIES an object write of `prefix` which does not carry the
    /// server-side-encryption header, written the two ways such a guardrail is written: the
    /// value comparison, and the test for the header's presence.
    fn header_policies(prefix: &str) -> Vec<(&'static str, String)> {
        vec![
            (
                "the header compared against the algorithm",
                format!(
                    "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Deny\",\
                     \"Principal\":\"*\",\"Action\":\"s3:PutObject\",\
                     \"Resource\":\"arn:aws:s3:::{prefix}/*\",\"Condition\":\
                     {{\"StringNotEquals\":{{\"s3:x-amz-server-side-encryption\":\"AES256\"}}}}}}]}}"
                ),
            ),
            (
                "the header's presence",
                format!(
                    "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Deny\",\
                     \"Principal\":\"*\",\"Action\":\"s3:PutObject\",\
                     \"Resource\":\"arn:aws:s3:::{prefix}/*\",\"Condition\":\
                     {{\"Null\":{{\"s3:x-amz-server-side-encryption\":\"true\"}}}}}}]}}"
                ),
            ),
        ]
    }

    /// RULE: Athena's result write carries the server-side-encryption headers the resolved
    /// result configuration asks for, so a bucket policy written over those headers' condition
    /// keys decides it by the values that write really sends.
    ///
    /// The rows differ along which encryption the configuration settled on — none, the
    /// S3-managed algorithm, and the KMS one under a key — and the policy is written both ways
    /// such a guardrail is written.
    #[test]
    fn the_result_write_carries_the_encryption_headers_its_configuration_asks_for() {
        let bucket = "sealed-results";
        let resource = s3_state::object_arn(bucket, "results/0b1a.csv");
        let principals = vec![format!(
            "arn:aws:iam::{}:root",
            ::engine::emulator_account_id()
        )];
        // (case, the encryption the configuration settled on, whether the write is denied)
        let cases: Vec<(&str, Option<s3_state::ObjectEncryption>, bool)> = vec![
            ("no encryption asked for at all", None, true),
            (
                "the S3-managed algorithm",
                Some(s3_state::ObjectEncryption {
                    sse_algorithm: Some(s3_state::DEFAULT_SSE_ALGORITHM.to_string()),
                    ..s3_state::ObjectEncryption::default()
                }),
                false,
            ),
            (
                "the KMS algorithm under a key",
                Some(s3_state::ObjectEncryption {
                    sse_algorithm: Some(s3_state::KMS_SSE_ALGORITHMS[0].to_string()),
                    kms_key_id: Some("arn:aws:kms:us-east-1:000000000000:key/k".to_string()),
                    ..s3_state::ObjectEncryption::default()
                }),
                // The policy of the first row admits only the S3-managed algorithm, so a
                // write naming another one is still denied by it; the second row admits any
                // write that names one at all.
                true,
            ),
        ];

        for (case, encryption, denied_by_value) in cases {
            let context = write_conditions(&encryption);
            for (policy_case, policy) in header_policies(bucket) {
                let request = iam::Request::new(RESULT_OBJECT_WRITE_ACTION, &resource, &principals)
                    .with_context(&context)
                    .with_published_keys(
                        s3_service::authorization::OBJECT_WRITE_CONDITION_KEYS,
                    );
                let decided = iam::resource_decision(&policy, &request);
                let expected = if policy_case == "the header's presence" {
                    encryption.is_none()
                } else {
                    denied_by_value
                };
                assert_eq!(
                    decided == Decision::Denied,
                    expected,
                    "case {case:?} under {policy_case:?}: expected denied == {expected}, got \
                     {decided:?} for the context {context:?}"
                );
            }
        }
    }

    /// RULE: the bucket a submission is verified against is the one its output location
    /// names, whatever prefix follows it, and a location that names no object store path
    /// names no bucket.
    #[test]
    fn the_verified_bucket_is_the_one_the_output_location_names() {
        // (case, the location, the bucket it names). The rows differ along whether the
        // location carries a prefix, how deep that prefix is, whether it ends with the
        // separator, and whether it is an Amazon S3 URI at all.
        let cases: Vec<(&str, &str, Option<&str>)> = vec![
            ("a bucket and a prefix", "s3://results/athena/", Some("results")),
            ("a prefix of several parts", "s3://results/a/b/c/", Some("results")),
            ("no trailing separator", "s3://results/athena", Some("results")),
            ("the bucket alone", "s3://results", Some("results")),
            ("the bucket alone, with a separator", "s3://results/", Some("results")),
            ("another scheme", "https://results/athena/", None),
            ("no scheme at all", "results/athena/", None),
            ("the scheme alone", "s3://", None),
        ];

        for (case, location, expected) in &cases {
            let actual = output_bucket(location);
            assert_eq!(
                actual.as_deref(),
                *expected,
                "case {case:?}: expected the bucket {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: each refusal is its fixed sentence with the value the request decided taken from
    /// the request — the bucket for the submission's refusal, the resolved object key for the
    /// write's.
    #[test]
    fn each_refusal_names_what_the_request_decided() {
        for bucket in ["amazon-reviews-pds", "results-eu", "a.b-c"] {
            let stated = unverifiable_output_bucket(bucket);
            let expected = format!("Unable to verify/create output bucket {bucket}");
            assert_eq!(
                stated, expected,
                "case {bucket:?}: expected {expected:?}, got {stated:?}"
            );
        }
        for uri in [
            "s3://denied/results/0b1a.csv",
            "s3://denied/0b1a.txt",
            "s3://other/deep/prefix/0b1a.csv",
        ] {
            let stated = result_write_denied_reason(uri);
            let expected = format!(
                "Access denied when writing output to url: {uri} . Please ensure you are \
                 allowed to access the S3 bucket. If specifying an expected bucket owner, \
                 confirm the bucket is owned by the expected account. If you are encrypting \
                 query results with KMS key, please ensure you are allowed to access your KMS \
                 key"
            );
            assert_eq!(
                stated, expected,
                "case {uri:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: a result write Amazon S3 refused reports the wording of the HALF that refused it:
    /// one sentence for every condition of the DESTINATION — the lead-in, the url the write
    /// addressed and the three remediation sentences — because the denied write tells those
    /// conditions apart for nobody, so a client reads the same text for a bucket policy and for
    /// an expected owner the destination does not meet; and the location sentence alone for a
    /// write the CALLER's own permissions do not cover, where no write was made for a
    /// destination to answer.
    ///
    /// The rows differ along the destination the write addressed: the prefix under the
    /// bucket, how deep it is, the object's own extension, and a location with no prefix at
    /// all.
    #[test]
    fn a_denied_result_write_is_worded_by_the_half_that_denied_it() {
        for uri in [
            "s3://denied/results/0b1a.csv",
            "s3://denied/0b1a.txt",
            "s3://other/deep/prefix/0b1a.csv",
            "s3://results-eu/a/b/c/7f2e-41aa.csv",
        ] {
            let stated = result_write_denied_reason(uri);
            assert!(
                stated.starts_with(&format!("Access denied when writing output to url: {uri} . ")),
                "case {uri:?}: expected the lead-in and the url the write addressed, got \
                 {stated:?}"
            );
            for remediation in [
                "Please ensure you are allowed to access the S3 bucket.",
                "If specifying an expected bucket owner, confirm the bucket is owned by the \
                 expected account.",
                "If you are encrypting query results with KMS key, please ensure you are \
                 allowed to access your KMS key",
            ] {
                assert!(
                    stated.contains(remediation),
                    "case {uri:?}: expected the remediation sentence {remediation:?}, got \
                     {stated:?}"
                );
            }
            assert_eq!(
                stated,
                expected_owner_refusal(Some("000000000001"), uri).unwrap_or_default(),
                "case {uri:?}: every condition of the destination that denies the write states \
                 the same sentence, got {stated:?}"
            );
            // The caller's half is the other wording: the location it may not write, and
            // nothing about a destination that answered.
            let by_caller = caller_write_denied_reason(uri);
            assert_eq!(
                by_caller,
                format!("Access denied when writing to location: {uri}"),
                "case {uri:?}: expected the location sentence, got {by_caller:?}"
            );
            assert_ne!(
                by_caller, stated,
                "case {uri:?}: the two halves are different conditions and are worded \
                 differently, got {by_caller:?} for both"
            );
        }
    }
}
