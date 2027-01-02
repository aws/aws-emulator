Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__cloudfront.deploy-cloudfront-publickey-and-keygroup-round-trip-and-delete
Issue-Key: cloudformation__cloudfront.deploy-cloudfront-publickey-and-keygroup-round-trip-and-delete|run#16|AssertionError|assert _iso_ms(pk["CreatedTime"]) == out["PublicKeyCreatedTime"], (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: c9c84a88dcda64cea3f76792b84b805753e63b36

# cloudformation__cloudfront: Fn::GetAtt on AWS::CloudFront::PublicKey CreatedTime is published in stack Outputs with the millisecond field's trailing zero stripped ('.53Z') instead of AWS's three-digit ISO-8601

> _Note: this issue was identified against the code base at commit `c9c84a88dcda64cea3f76792b84b805753e63b36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStacks

## Description
ONE net-new cause.

Cause 1 of 1: the string CloudFormation publishes for a stack Output whose Value is {"Fn::GetAtt": ["<PublicKey>", "CreatedTime"]} over an AWS::CloudFront::PublicKey is rendered with a variable-length fractional-second field — trailing zeros are stripped — so an instant whose millisecond field is a multiple of 10 is emitted with two fractional digits instead of three, and no longer equals the same attribute read back from CloudFront GetPublicKey. Failing check: cloudformation__cloudfront.deploy-cloudfront-publickey-and-keygroup-round-trip-and-delete.

This is the SAME root cause already described for the sibling attribute in open issue 20261214T015058Z-cloudformation-cloudfront-a-fn-getatt-timestamp-attribute-is.md (which records the defect on AWS::CloudFront::KeyGroup LastModifiedTime). That issue does not carry this failure's replay key and the suite did not mark this check as owned by it, so the failure is filed here; the same formatter fix closes both, and this issue should be closed together with it.

AWS: Smithy (services/service-com-amazonaws-cloudfront-cloudfront2020-05-31) — com.amazonaws.cloudfront#PublicKey.CreatedTime is a required member targeting `timestamp` ("The date and time when the public key was uploaded."), served over CloudFront's REST-XML wire as a UTC ISO-8601 instant. CloudFormation resolves Fn::GetAtt on that attribute into DescribeStacks Outputs[].OutputValue as a STRING in that same form: `<yyyy>-<MM>-<dd>T<HH>:<mm>:<ss>.<SSS>Z` — exactly three zero-padded fractional digits and a literal 'Z' — and that string is byte-identical to the same instant read from cloudfront GetPublicKey. The instant itself is a per-run value from the emulator's own state; the FORM (UTC, 'Z', exactly three zero-padded fractional digits) is the requirement.

Emulator: the fractional field is rendered with trailing zeros trimmed. In the replay cloudfront GetPublicKey returned a CreatedTime that renders at millisecond precision as '2026-12-18T08:37:25.530Z', while the stack Output PublicKeyCreatedTime for Fn::GetAtt [PublicKey, CreatedTime] over the same resource was '2026-12-18T08:37:25.53Z' — the same instant, one digit short. Both calls answer 200; no status or error code diverges, only the serialization. The defect is latent for ~90% of instants and appears only when the millisecond value is a multiple of 10, which is why the sibling KeyGroup assertion passed in this run and the PublicKey one failed (the reverse of the earlier run recorded in 20261214T015058Z).

Why: a client that parses a timestamp Output with a fixed-width millisecond ISO-8601 parser (strict `%Y-%m-%dT%H:%M:%S.%fZ` with three digits) rejects or mis-parses the short form, and a client that compares or hashes the Output string against the same attribute read back from CloudFront — exactly what this check and any drift or consistency checker does — sees two different strings for one instant. Because the short form appears only for instants whose milliseconds end in zero, the breakage looks like a flake rather than a formatting bug.

Fix: the CloudFormation Fn::GetAtt attribute-to-string rendering for timestamp-typed resource attributes (the component that resolves Fn::GetAtt into Outputs[].OutputValue), which must format a fixed three-digit zero-padded millisecond fraction instead of trimming trailing zeros; apply it to the CloudFront GetAtt-exposed timestamp attributes (PublicKey.CreatedTime, KeyGroup.LastModifiedTime) so the Output and the CloudFront read agree.

Traces: cloudformation__cloudfront.deploy-cloudfront-publickey-and-keygroup-round-trip-and-delete.

## Evidence
Failing check cloudformation__cloudfront.deploy-cloudfront-publickey-and-keygroup-round-trip-and-delete [mismatch], assertion at check line 221:

    assert _iso_ms(pk["CreatedTime"]) == out["PublicKeyCreatedTime"], (
    AssertionError: GetPublicKey CreatedTime '2026-12-18T08:37:25.530Z' != GetAtt '2026-12-18T08:37:25.53Z'

where the check's `_iso_ms` renders a parsed timestamp as `dt.strftime("%Y-%m-%dT%H:%M:%S.") + f"{dt.microsecond // 1000:03d}Z"` — three zero-padded fractional digits.

Expected (AWS): the stack Output PublicKeyCreatedTime, declared as {"Value": {"Fn::GetAtt": ["PublicKey", "CreatedTime"]}}, carries the public key's upload instant as UTC ISO-8601 with exactly three zero-padded fractional digits and a 'Z', byte-identical to the same instant from cloudfront GetPublicKey. Fixed text: the '-', 'T', ':' and '.' separators and the trailing 'Z'; variable parts: the date, time and millisecond fields, taken from the emulator's own state for that public key (the instant shown is one run's value, not part of the requirement).

Actual (emulator): DescribeStacks returned OutputValue '2026-12-18T08:37:25.53Z' for that Output — two fractional digits, the trailing zero of the 530 ms field dropped — while cloudfront GetPublicKey returned the same instant, which renders as '2026-12-18T08:37:25.530Z'.

Smithy (services/service-com-amazonaws-cloudfront-cloudfront2020-05-31): com.amazonaws.cloudfront#PublicKey — members Id (required), CreatedTime (required, target `timestamp`), PublicKeyConfig (required).

Related open issue, same root cause on the sibling attribute: 20261214T015058Z-cloudformation-cloudfront-a-fn-getatt-timestamp-attribute-is.md.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite.
2. Replay check cloudformation__cloudfront.deploy-cloudfront-publickey-and-keygroup-round-trip-and-delete. It creates a stack holding an AWS::CloudFront::PublicKey and an AWS::CloudFront::KeyGroup referencing it, with Outputs PublicKeyCreatedTime = {"Fn::GetAtt": ["PublicKey", "CreatedTime"]} and KeyGroupLastModifiedTime = {"Fn::GetAtt": ["KeyGroup", "LastModifiedTime"]}, and waits for CREATE_COMPLETE.
3. Read the Outputs with cloudformation DescribeStacks and the key with cloudfront GetPublicKey(Id=<PublicKey Ref>).
4. Render GetPublicKey's PublicKey.CreatedTime as UTC ISO-8601 with exactly three zero-padded fractional digits and a 'Z' and compare it to the PublicKeyCreatedTime OutputValue: whenever the created instant's millisecond field is a multiple of 10, the OutputValue is a digit short — '...T08:37:25.53Z' against '...T08:37:25.530Z' — and the equality fails.
5. Inspect any GetAtt-resolved timestamp Output whose source instant ends in a zero millisecond to see it deterministically; the same trimming applies to KeyGroup.LastModifiedTime.
