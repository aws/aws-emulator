Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.simpledbv2#SimpleDBv2
Issue-Commit: 914ed1290a718fb918818eb48259d1f36b43a7ec

# The same-token conflict table claims "one row each" for the parameters a repeat may differ in, while `s3SseAlgorithm` has no row in it or in the crate's other conflict suite — so one clause of `started_with` is asserted nowhere

_Filed: 2027-01-02T08:58:01Z_
_Operation: StartDomainExport | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `914ed1290a718fb918818eb48259d1f36b43a7ec`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StartDomainExport` answers a `clientToken` repeat by comparing the repeat against the record the token names, clause by clause, in `StoredExport::started_with` (src/state.rs:456-471). That function compares SIX parameters: `domainName`, `s3Bucket`, `s3KeyPrefix`, `s3SseAlgorithm`, `s3SseKmsKeyId` and `s3BucketOwner`; any clause that fails is the `ConflictException` the `clientToken` documentation names.

The suite that enumerates those clauses states that it covers all of them — `tests/all/domain_export_lifecycle.rs:576` introduces its table as "The parameter changes a same-token repeat may differ in, one row each" — and then omits one: its six rows cover `domainName`, `s3Bucket`, `s3KeyPrefix` (changed and dropped), `s3SseKmsKeyId` and `s3BucketOwner`, and no row changes `s3SseAlgorithm`. The crate's OTHER conflict table, `tests/all/start_domain_export_idempotency_window.rs:252-255` ("The rows differ along WHICH parameter the repeat changed …"), covers only `domainName`, `s3Bucket` and `s3KeyPrefix`, so the union of both suites still never varies `s3SseAlgorithm` between two same-token starts (`rg 's3SseAlgorithm' tests/` shows every occurrence is either the same value in BOTH calls of a replay row, or a single non-repeat start).

So the `s3_sse_algorithm` clause of `started_with` (src/state.rs:468) is the one comparison in that function no test in this crate exercises, behind a comment that says every clause has a row. The omission is not accidental-looking noise: the table's base row is `.sse("KMS").kms_key("alias/first")` (tests/all/domain_export_lifecycle.rs:580-584), so a naively-written row that changed only `s3SseAlgorithm` to `AES256` would keep the KMS key and be answered by `InvalidParameterCombinationException` (src/ops/start_domain_export.rs:214-229) before the idempotency check at :296-324 is ever reached — which is exactly why this clause needs a row of its own (e.g. a first call with `s3SseAlgorithm=AES256` and no key, repeated with `s3SseAlgorithm=KMS` and no key, which is a valid combination and differs only in the algorithm). A contributor reading "one row each" concludes the clause is pinned when it is not, and a regression that dropped `&& self.s3_sse_algorithm.as_deref() == s3_sse_algorithm` from `started_with` — turning a changed-algorithm repeat from a `ConflictException` into a replay of an export written under a different encryption — would pass the whole suite.

No response and no existing assertion changes when the missing row is added; what changes is that the claim the comment makes becomes true.

## Evidence

The clause set the comparison implements — services/service-com-amazonaws-simpledbv2-simpledbv2/src/state.rs:456-471:

    pub fn started_with(
        &self,
        domain_name: &str,
        s3_bucket: &str,
        s3_key_prefix: Option<&str>,
        s3_sse_algorithm: Option<&str>,
        s3_sse_kms_key_id: Option<&str>,
        s3_bucket_owner: Option<&str>,
    ) -> bool {
        self.domain_name == domain_name
            && self.s3_bucket == s3_bucket
            && self.s3_key_prefix.as_deref() == s3_key_prefix
            && self.s3_sse_algorithm.as_deref() == s3_sse_algorithm
            && self.s3_sse_kms_key_id.as_deref() == s3_sse_kms_key_id
            && self.s3_bucket_owner.as_deref() == s3_bucket_owner
    }

and the handler that feeds it all six, services/service-com-amazonaws-simpledbv2-simpledbv2/src/ops/start_domain_export.rs:301-308:

                if existing.started_with(
                    &input.domain_name,
                    &input.s3_bucket,
                    input.s3_key_prefix.as_deref(),
                    input.s3_sse_algorithm.as_deref(),
                    input.s3_sse_kms_key_id.as_deref(),
                    input.s3_bucket_owner.as_deref(),
                ) {

The census claim — services/service-com-amazonaws-simpledbv2-simpledbv2/tests/all/domain_export_lifecycle.rs:576-578:

    /// The parameter changes a same-token repeat may differ in, one row each.
    #[tokio::test]
    async fn a_repeat_with_the_same_token_and_changed_parameters_conflicts() {

and the rows under it (tests/all/domain_export_lifecycle.rs:586-634), whose `case` labels are exactly:

            "a different domainName", "a different s3Bucket", "a different s3KeyPrefix",
            "a dropped s3KeyPrefix", "a different s3SseKmsKeyId", "a different s3BucketOwner"

— no row for `s3SseAlgorithm`, while the base every row is compared against fixes it (tests/all/domain_export_lifecycle.rs:580-584):

    let base = StartCase::new("base", "conflicts", "conflict-bucket")
        .prefix("one/")
        .sse("KMS")
        .kms_key("alias/first")
        .bucket_owner("000000000000");

The crate's other conflict table does not fill the hole — services/service-com-amazonaws-simpledbv2-simpledbv2/tests/all/start_domain_export_idempotency_window.rs:252-255:

    /// The rows differ along WHICH parameter the repeat changed and along whether the name
    /// it changed to is one the registry holds — a live domain, a deleted one, one that
    /// never existed — because the rule is that the token decides the answer before the
    /// registry is consulted at all.

its `conflict_rows()` (:256-308) varies only `repeat_domain`, `repeat_bucket` and `s3KeyPrefix`; its `replay_rows()` (:126-179) do mention `s3SseAlgorithm` (:149, :156, :166) but pass the SAME body to both calls (:191-198, `let request = body(...)` used twice), so they assert a replay rather than the algorithm clause.

Why the missing row is not trivially writable, and therefore worth its own row: services/service-com-amazonaws-simpledbv2-simpledbv2/src/ops/start_domain_export.rs:210-229 refuses a `s3SseKmsKeyId` whose algorithm is not `KMS` with `InvalidParameterCombinationException` BEFORE the idempotency block at :296:

        if input.s3_sse_kms_key_id.is_some()
            && input.s3_sse_algorithm.as_deref() != Some(SSE_ALGORITHM_KMS)

Test coverage summary: `rg 's3SseAlgorithm|s3_sse_algorithm' services/service-com-amazonaws-simpledbv2-simpledbv2/tests` returns tests/all/domain_export_lifecycle.rs:303-483 (round-trip of the stored member), tests/all/start_domain_export_idempotency_window.rs:149/156/166 (identical in both calls), tests/all/minted_identifier_layout.rs:93/100, tests/all/refusal_message_wording.rs:453/534 and tests/all/export_write_nothing_answered.rs:121 — none of which varies the member across a same-token pair, so `state.rs:468` is asserted by nothing.

## Steps to Reproduce

1. Open services/service-com-amazonaws-simpledbv2-simpledbv2/src/state.rs:456-471 and list the six clauses `started_with` compares.
2. Open services/service-com-amazonaws-simpledbv2-simpledbv2/tests/all/domain_export_lifecycle.rs:576 and read the table's own claim: "The parameter changes a same-token repeat may differ in, one row each."
3. Read the six rows at :586-634 and match their `case` labels against the six clauses: `s3SseAlgorithm` has no row (`s3KeyPrefix` has two).
4. Check the crate's other conflict table, tests/all/start_domain_export_idempotency_window.rs:252-308: its rows vary only `domainName`, `s3Bucket` and `s3KeyPrefix`; its replay rows at :126-179 send the same body twice (:191-198), so they never vary the algorithm either.
5. Confirm with `rg 's3SseAlgorithm' services/service-com-amazonaws-simpledbv2-simpledbv2/tests` that no test sends two same-`clientToken` starts differing in `s3SseAlgorithm`.
6. Delete `&& self.s3_sse_algorithm.as_deref() == s3_sse_algorithm` from src/state.rs:468 and run `cargo test -p service-com-amazonaws-simpledbv2-simpledbv2 --test all`: every test still passes, although a repeat that changed only the algorithm now replays the first export instead of answering the documented `ConflictException`.
