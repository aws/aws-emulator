Issue-Severity: MEDIUM
Issue-Gap-Class: event-propagation
Issue-Commit: 031f15baee71e83f82ebc126019ba02d1ca950c7

# The Firehose hand-over resolves the delivery stream from DeliveryStreamArn alone, though the crate's own rule says a member name is no evidence of what its value is

_Filed: 2026-12-07T23:04:20Z_
_Operation: SendVoiceMessage | Class: event-propagation_

> _Note: this issue was identified against the code base at commit `031f15baee71e83f82ebc126019ba02d1ca950c7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

An accepted voice message is published to the event destinations of the configuration set it names (`crate::state::voice_events::publish`, called from the `SendVoiceMessage` handler). For a Kinesis Data Firehose destination, the hand-over reads the delivery stream from ONE member only — `KinesisFirehoseDestination$DeliveryStreamArn` — and requires it to be an ARN of resource type `deliverystream`; anything else is traced as "names no delivery stream" and the hand-over returns, delivering nothing. `KinesisFirehoseDestination$IamRoleArn` is never consulted as a possible stream.

This crate has already decided, in writing and for exactly this member pair, that the member NAME says nothing about what the value is: `ops/types/authorization.rs` scans EVERY ARN-bearing member of the definition through one value predicate, and justifies that choice by quoting this model's crossed Firehose member documentation. The publication path contradicts that rule: the same pair is read value-first when deciding a cross-account pass-role refusal, and member-name-first when deciding where the records go. The consequence is a silent event-propagation failure — a caller that files the delivery-stream ARN in `IamRoleArn` (the member this model documents as "the Amazon Kinesis Data Firehose destination that you want to use in the event destination") gets a 200 from `CreateConfigurationSetEventDestination`, a 200 and a `MessageId` from `SendVoiceMessage`, and no record ever reaches the stream; only a `tracing::warn!` records that nothing was delivered.

This is NOT the already-fixed "an accepted voice message publishes no event at all" gap: publication exists and works for the un-crossed layout (pinned by `tests/all/voice_event_publication.rs`). What is missing is one reading of the crossed pair — resolving the stream from whichever member carries the `deliverystream` ARN, which is what the crate's own pass-role scan already does with `service_common::arn`. A value-based reading leaves every existing response and test unchanged, because the suite's rows carry the stream ARN in `DeliveryStreamArn` and an `iam` role ARN in `IamRoleArn`.

## Evidence

Smithy model (`smithy_query(query="shape",shape="KinesisFirehoseDestination")`) — the two members are documented CROSSED:
  * `DeliveryStreamArn`: "The Amazon Resource Name (ARN) of an IAM role that can write data to an Amazon Kinesis Data Firehose stream."
  * `IamRoleArn`: "The Amazon Resource Name (ARN) of the Amazon Kinesis Data Firehose destination that you want to use in the event destination."

This crate's stated rule, citing that same crossover — `src/ops/types/authorization.rs:84-92`:
  "/// WHICH VALUE decides, not which member carries it: the question is what the request hands
   /// this service, so EVERY ARN-bearing member of the definition ([`passed_arns`]) is read through the one value predicate
   /// [`names_another_accounts_role`]. Keying the scan to member names would make the same
   /// value a refusal in one member and a stored destination in another, which it is not — and
   /// this model's own member documentation crosses the two Firehose members over
   /// ... documents `DeliveryStreamArn` as \"the ARN of an IAM role\" and `IamRoleArn` as the
   /// Firehose destination), so no member name is evidence of what its value is."
and the scan that implements it over both members — `src/ops/types/authorization.rs:118-119`:
  "kinesis_firehose.and_then(|destination| destination.delivery_stream_arn.as_deref()),
   kinesis_firehose.and_then(|destination| destination.iam_role_arn.as_deref()),"

The publication path that breaks it — `src/state/voice_events.rs:338-357`:
  "let Some(stream_arn) = named(firehose.delivery_stream_arn.as_deref()) else {
       ::tracing::warn!(... \"the Amazon Data Firehose destination of an event destination names no delivery stream\"); return; };
   let Some(stream) = ::service_common::arn::resource_id_of_type(stream_arn, DELIVERY_STREAM_RESOURCE_TYPE).filter(|name| !name.is_empty())
   else { ::tracing::warn!(...); return; };"
— `firehose.iam_role_arn` is never read here, and the send is already answered, so the drop is silent (`src/ops/send_voice_message.rs:347-359`: "Delivery is best effort and never fails the send").

Test coverage: `tests/all/voice_event_publication.rs:446-450` is the only publication row for Firehose and carries the un-crossed layout (`"DeliveryStreamArn": "arn:aws:firehose:{REGION}:{account}:deliverystream/voice-events"`, `"IamRoleArn": "arn:aws:iam::{account}:role/voice-events"`), so no test pins the crossed layout in either direction; `tests/all/passed_role_arn_scan.rs:57-60` pins the value-based role scan over both members.

## Steps to Reproduce

1. Grant the account the legacy-surface entitlement (`ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState::legacy_surface_entitled = true`) as the suites do, and create a Firehose delivery stream in the emulator.
2. `POST /v1/sms-voice/configuration-sets` with `{"ConfigurationSetName": "voice-events"}` → 200.
3. `POST /v1/sms-voice/configuration-sets/voice-events/event-destinations` with `{"EventDestinationName":"to-firehose","EventDestination":{"Enabled":true,"MatchingEventTypes":["INITIATED_CALL","RINGING","ANSWERED","COMPLETED_CALL"],"KinesisFirehoseDestination":{"IamRoleArn":"arn:aws:firehose:us-east-1:<account>:deliverystream/voice-events","DeliveryStreamArn":"arn:aws:iam::<account>:role/voice-events"}}}` — the layout this model's member documentation describes → 200.
4. `POST /v1/sms-voice/voice/message` with `{"ConfigurationSetName":"voice-events","DestinationPhoneNumber":"+12065550100","Content":{"PlainTextMessage":{"Text":"hello"}}}` → 200 with a `MessageId`.
5. Read the delivery stream: no record arrived. Only a `warn` was traced ("the Amazon Data Firehose destination of an event destination names no delivery stream"), because `published_to_stream` looked for the `deliverystream` ARN in `DeliveryStreamArn` only — while the same definition sent to `CreateConfigurationSetEventDestination` would have been refused for a cross-account role found in EITHER member.
