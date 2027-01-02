Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis.stream-arn-from-other-region-endpoint-and-unresolvable-key-ids-rejected
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis.stream-arn-from-other-region-endpoint-and-unresolvable-key-ids-rejected|run#43|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 0e89f43af3e107b7a0d15b6c8faf46c22a2feef1

# kinesis: a stored resource policy's single-element Action list is returned verbatim instead of collapsed to a bare string

> _Note: this issue was identified against the code base at commit `0e89f43af3e107b7a0d15b6c8faf46c22a2feef1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResourcePolicy

## Description
Cause 1 of 1: Kinesis resource-policy round-trip does not canonicalise a one-element `Action` array. Failing check id: kinesis.stream-arn-from-other-region-endpoint-and-unresolvable-key-ids-rejected.

AWS: recorded behavior only. The Smithy model (services/service-com-amazonaws-kinesis-kinesis-20131202) types both PutResourcePolicy.Policy and GetResourcePolicyOutput.Policy as the opaque string shape `Policy` and states nothing about its contents, so the requirement comes from the recording: when a policy document is put with a Statement whose `Action` is a JSON array holding exactly ONE action, AWS stores and returns the document with that member collapsed to a bare JSON string — `"Action": "<the one action>"` — while every other member of the statement (`Effect`, `Principal`, `Resource`, `Version`) comes back exactly as sent. The collapse is of the general form 'a single-element Action array becomes the string it contains'; the particular action name, principal ARN and resource ARN in any one run are values taken from the request, not part of the requirement.

Emulator: PutResourcePolicy is accepted and GetResourcePolicy returns the document with the array preserved: the statement reads `Action: ["kinesis:DescribeStreamSummary"]` (a one-element list) where AWS returns `Action: "kinesis:DescribeStreamSummary"`. The check's own rendering of the returned statement, with the account id and stream ARN masked, is `[{'Effect': 'Allow', 'Principal': {'AWS': 'arn:aws:iam::<account>:root'}, 'Action': ['kinesis:DescribeStreamSummary'], 'Resource': '<stream-arn>'}]`. No error, no status divergence — the document body itself differs. All earlier assertions of the check (the cross-Region InvalidArgumentException refusals of PutResourcePolicy/RegisterStreamConsumer, the KMSNotFoundException refusals of StartStreamEncryption, and the fact that the refused calls left nothing on the stream) passed; this is the sole divergence.

Why: a client that reads back its own policy and compares it to what AWS canonicalises — a drift detector, an idempotent put-if-changed, a CloudFormation-style diff, or any policy parser that expects AWS's canonical form where a lone action is a string — sees a perpetual difference against the emulator and either loops re-putting the same policy or reports spurious drift. Code that indexes `Statement[i]["Action"]` as a string (valid against AWS for a single-action statement) gets a list and raises a type error.

Fix: the resource-policy state/serialization path for Kinesis — whichever of the PutResourcePolicy handler (on store) or the GetResourcePolicy handler (on read) owns the document, it must canonicalise a Statement's single-element `Action` array to the bare string before the document is handed back, leaving multi-element arrays and all other members untouched.

Traces: kinesis.stream-arn-from-other-region-endpoint-and-unresolvable-key-ids-rejected (the assertion fires at the final PutResourcePolicy/GetResourcePolicy round trip on the stream's home endpoint).

## Evidence
Check: kinesis.stream-arn-from-other-region-endpoint-and-unresolvable-key-ids-rejected

Sequence: CreateStream -> wait ACTIVE -> (cross-Region refusals, all correct) -> StartStreamEncryption with the stream's own key by alias then by key ARN (both accepted) -> PutResourcePolicy(ResourceARN=<stream arn>, Policy={"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"arn:<partition>:iam::<account>:root"},"Action":["kinesis:DescribeStreamSummary"],"Resource":"<stream arn>"}]}) -> GetResourcePolicy(ResourceARN=<stream arn>).

Expected (AWS, recorded): the returned Policy parses to exactly one statement whose graded members are
  Effect   = "Allow"
  Principal= {"AWS": "arn:<partition>:iam::<account>:root"}
  Action   = "kinesis:DescribeStreamSummary"   <-- bare string, collapsed from the one-element array
  Resource = "<stream arn>"

Actual (emulator): the returned Policy parses to one statement that is identical EXCEPT
  Action   = ["kinesis:DescribeStreamSummary"]  <-- array preserved

AssertionError raised by the check:
  the home endpoint stored statement(s) [{'Effect': 'Allow', 'Principal': {'AWS': 'arn:aws:iam::<account>:root'}, 'Action': ['kinesis:DescribeStreamSummary'], 'Resource': '<stream-arn>'}], expected exactly one with Effect Allow, Principal the account root, Action 'kinesis:DescribeStreamSummary' and Resource the stream ARN

(The account id and stream ARN above are masked by the check; they are request/state values, not part of the requirement. HTTP status 200 and no error code on either call — the divergence is purely in the policy document's JSON shape.)

## Steps to Reproduce
1. kinesis.CreateStream(StreamName=<name>, ShardCount=1); wait until DescribeStreamSummary reports StreamStatus ACTIVE and take StreamARN.
2. kinesis.PutResourcePolicy(ResourceARN=<that StreamARN>, Policy=json.dumps({"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"arn:<partition>:iam::<account>:root"},"Action":["kinesis:DescribeStreamSummary"],"Resource":"<that StreamARN>"}]})) — note Action is a JSON array with exactly one element.
3. kinesis.GetResourcePolicy(ResourceARN=<that StreamARN>) and json.loads the returned Policy.
4. Inspect Statement[0]["Action"]: AWS returns the bare string "kinesis:DescribeStreamSummary"; the emulator returns the list ["kinesis:DescribeStreamSummary"].
5. Re-run the full check to confirm: kinesis.stream-arn-from-other-region-endpoint-and-unresolvable-key-ids-rejected.
