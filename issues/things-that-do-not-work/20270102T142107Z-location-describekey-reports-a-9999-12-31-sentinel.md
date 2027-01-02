Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: location.create-key-publishes-an-api-key-arn-and-describe-key-returns-its-restrictions
Issue-Shape-Id: com.amazonaws.location#LocationService
Issue-Key: location.create-key-publishes-an-api-key-arn-and-describe-key-returns-its-restrictions|run#18|AssertionError|assert "ExpireTime" not in described, (
Issue-Finder-Service: com.amazonaws.location#LocationService
Issue-Trace-Services: com.amazonaws.location#LocationService
Issue-Commit: 2cd53184c256a849dec17a9cfd3be697578847fc

# location DescribeKey reports a 9999-12-31 sentinel ExpireTime for a key created with NoExpiry instead of omitting the member

> _Note: this issue was identified against the code base at commit `2cd53184c256a849dec17a9cfd3be697578847fc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeKey

## Description
Cause 1 of 1: DescribeKey invents an expiry for a never-expiring API key.

AWS: Smithy (services/service-com-amazonaws-location-locationservice/smithy-model/com-amazonaws-location-locationservice.json) models CreateKey.NoExpiry (Boolean) with the doc "Optionally set to true to set no expiration time for the API key. One of NoExpiry or ExpireTime must be set", and CreateKey.ExpireTime as "The optional timestamp for when the API key resource will expire". DescribeKey's output declares ExpireTime (Timestamp, date-time, sensitive) as required, but recorded behavior only: for a key created with NoExpiry=true real Amazon Location answers 200 with NO ExpireTime member at all in the DescribeKey body — a key with no expiry has no expiry instant to report, and the modelled `required` is not honoured by the service for this case. The behavioral check asserts exactly that (`assert "ExpireTime" not in described`).

Emulator: DescribeKey on a key created with `NoExpiry=True` returns an ExpireTime of 9999-12-31T23:59:59 (replay: "a key created with NoExpiry described an ExpireTime datetime.datetime(9999, 12, 31, 23, 59, 59, tzinfo=tzlocal())"). CreateKey stores the chosen expiry as an absent value (crate::state::chosen_expiry returns no instant for NoExpiry), and DescribeKey then projects that absence through a far-future sentinel rather than leaving the member off the wire. The sentinel year/instant is the emulator's own invention — it appears in no recording and in no part of the model.

Why: a client cannot distinguish a key that never expires from one that expires at the end of year 9999. Code that branches on `"ExpireTime" in response` (the documented way to tell a no-expiry key apart) takes the expiring branch; code that renders or compares the expiry shows an absurd date; code that recreates a key from a Describe round-trip sends ExpireTime=9999-12-31T23:59:59 instead of NoExpiry=true, producing a key with a different configuration than the one it read. The same projection is what UpdateKey/ListKeys read-back would have to agree with, so the wrong value spreads through any no-expiry key's lifecycle.

Fix: the DescribeKey handler's output projection and the state accessor it calls — services/service-com-amazonaws-location-locationservice/src/ops/describe_key.rs builds `expire_time` unconditionally from `key.reported_expire_time()`, so the absent expiry stored by CreateKey is materialised as a sentinel instant. The member must be omitted when the stored expiry is absent (a key created with NoExpiry), and carry the stored instant otherwise; the no-expiry sentinel in `crate::state` (ApiKey::reported_expire_time) should not exist at all.

Traces: location.create-key-publishes-an-api-key-arn-and-describe-key-returns-its-restrictions.

## Evidence
Check: location.create-key-publishes-an-api-key-arn-and-describe-key-returns-its-restrictions (mismatch).

Request: CreateKey(KeyName=<unique>, Restrictions={AllowActions:[geo-maps:GetStaticMap, geo-maps:GetTile], AllowResources:[arn:aws:geo-maps:<region>::provider/default]}, NoExpiry=true, Description="sim2real api key"), then DescribeKey(KeyName=<same name>).

Expected (AWS, per the recorded check): DescribeKey answers 200 and the body contains NO ExpireTime member.

Actual (emulator): DescribeKey answers 200 with ExpireTime = 9999-12-31T23:59:59 (datetime.datetime(9999, 12, 31, 23, 59, 59, tzinfo=tzlocal())). The assertion that fires is:
  AssertionError: a key created with NoExpiry described an ExpireTime datetime.datetime(9999, 12, 31, 23, 59, 59, tzinfo=tzlocal())

The requirement is structural — the member's presence — not the particular instant: 9999-12-31T23:59:59 is the emulator's sentinel, and ANY value in that member for a NoExpiry key is the divergence. The key name in the request is a per-run unique value and is not part of the requirement.

Source of the projection: services/service-com-amazonaws-location-locationservice/src/ops/describe_key.rs:187 — `expire_time: crate::state::to_date_time(key.reported_expire_time())`, fed by the absent expiry CreateKey stores (services/.../src/ops/create_key.rs:207-261, `crate::state::chosen_expiry(...)` -> no instant for NoExpiry).

## Steps to Reproduce
1. Boot the emulator and point a botocore `location` client at it.
2. loc.create_key(KeyName="k-noexpiry", Restrictions={"AllowActions": ["geo-maps:GetTile"], "AllowResources": ["arn:aws:geo-maps:<region>::provider/default"]}, NoExpiry=True, Description="sim2real api key")
3. described = loc.describe_key(KeyName="k-noexpiry")
4. Observe `"ExpireTime" in described` is True and its value is 9999-12-31T23:59:59; AWS returns the body without that member.
5. Equivalently: replay check location.create-key-publishes-an-api-key-arn-and-describe-key-returns-its-restrictions.
