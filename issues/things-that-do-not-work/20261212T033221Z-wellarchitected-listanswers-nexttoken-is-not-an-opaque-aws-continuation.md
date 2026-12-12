Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-pagination-and-limit-validation
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-pagination-and-limit-validation
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|ListAnswers|2xx->2xx|$.NextToken
Issue-Finder-Service: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Trace-Services: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Commit: 41df4881c0a4e097230af937c309337e1be563cd

# ListAnswers NextToken is not an opaque AWS continuation token: it carries a cleartext page ordinal prefix

> _Note: this issue was identified against the code base at commit `41df4881c0a4e097230af937c309337e1be563cd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAnswers

## Description
Cause 1 of 1: the NextToken that ListAnswers mints for a truncated answer page is not shaped like the opaque continuation token AWS returns — it is a compound value whose first field is the cleartext page ordinal, joined by '-' to a base64-looking body.

AWS: Smithy (com-amazonaws-wellarchitected-wellarchitectedapiservicelambda) ListAnswers — GET /workloads/{WorkloadId}/lensReviews/{LensAlias}/answers, paginated {inputToken: NextToken, outputToken: NextToken, pageSize: MaxResults}; ListAnswersOutput.NextToken @pattern ^[A-Za-z0-9+/=_-]+$. The model states no internal structure for the token, so beyond the pattern this is recorded behavior only: the recording's NextToken is a single opaque service-minted value with no client-readable field structure and no readable page position, and only a token the service itself issued continues a listing (anything else is refused with the ValidationException the operation models).

Emulator: for the same truncated page the emulator answers 200 with a NextToken of the form "<page-ordinal>-<base64 body>" — the replayed step returned a token whose leading characters are the ordinal '0' and a '-' separator before the body (sample from this run: '0-fTQqXNZcwpCb8zNIbwFyZUUtZ6DDfLOISR3LE6ylbm4MirkR8HZnmkyvAz8xT_MdBzJI6_LMfIWObgXTs='; the ordinal and body differ per run, the "<ordinal>-" shape is the defect). The replay reports $.NextToken as a shape mismatch against the recorded token shape (expected '<shaped-not-asserted>'), status 200 in both.

Why: a client must treat a continuation token as opaque and AWS's is opaque, but a token that publishes its own page position changes what the API tolerates. Code or a conformance test can synthesise "7-<anything>" or edit the ordinal of a token it holds; the emulator will page from that position, while AWS refuses a token it never issued. So pagination-tampering and token-validation tests pass against the emulator and fail against AWS, and tooling that treats the token as a single base64 value (decode / re-encode a stored cursor) breaks on the compound form. It also leaks internal paging state onto the wire.

Fix: the ListAnswers handler's pagination-token minting and parsing — the NextToken codec used by the wellarchitected listing handlers. Mint ONE opaque token that encodes the whole cursor (no cleartext ordinal field, no separator-delimited internal fields) and keep the output within ^[A-Za-z0-9+/=_-]+$, and have the parse side accept only tokens the service minted for that listing scope, refusing anything else with the modeled ValidationException rather than decoding a position out of it.

Traces: wellarchitected-pagination-and-limit-validation#task#7 (ListAnswers, truncated page with MaxResults below the answer count).

No open issue covers this: the nearest wellarchitected issues are '20261120T200450Z-wellarchitected-listanswers-refuses-an-undefined-pillarid-with-a-constant' (the PillarId ValidationException message on the same operation, a different cause) and the pagination-token issues filed for other services (e.g. '20261108T072651Z-workspaces-describeworkspacebundles-nexttoken-is-an-internal-positional-offset-not'), which are the same class of defect in a different service crate.

## Evidence
Replay cluster (service=wellarchitected, operation=ListAnswers, verdict=mismatch, expected_status=200, actual_status=200), fixture wellarchitected-pagination-and-limit-validation step task#7, affected_count=1:
  $.NextToken: value_mismatch (expected '<shaped-not-asserted>', got '0-fTQqXNZcwpCb8zNIbwFyZUUtZ6DDfLOISR3LE6ylbm4MirkR8HZnmkyvAz8xT_MdBzJI6_LMfIWObgXTs=')
Expected: an opaque continuation token with no client-interpretable internal structure (no cleartext page ordinal), matching ListAnswersOutput.NextToken @pattern ^[A-Za-z0-9+/=_-]+$.
Actual: a '<page-ordinal>-<base64 body>' compound token; the ordinal is the page position the emulator will resume from, so an edited or hand-built ordinal is honoured instead of being refused as a token the service never issued.

## Steps to Reproduce
1. Create a workload and a lens review with more answers than one page (the fixture's workload/lens pair).
2. GET /workloads/{WorkloadId}/lensReviews/{LensAlias}/answers?MaxResults=<less than the answer count> (ListAnswers) — the step replayed as wellarchitected-pagination-and-limit-validation#task#7.
3. Read NextToken in the 200 response: it begins with a decimal page ordinal followed by '-' instead of being a single opaque token.
4. Re-issue the same GET with NextToken set to a hand-built value whose ordinal is changed (e.g. the same body with the leading ordinal replaced): the emulator pages from that position instead of refusing a token it never issued.
