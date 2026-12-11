Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: aff2215ca18bf49f27fba7970754b88c72cd1638

# The date-time timestamp rule is implemented twice: service-wide at the protocol seam and again by hand in three types modules

_Filed: 2026-12-08T10:30:49Z_
_Operation: UpdateCampaignSchedule | Class: maintainability_

> _Note: this issue was identified against the code base at commit `aff2215ca18bf49f27fba7970754b88c72cd1638`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The rule "a member targeting `TimeStamp` travels as an RFC 3339 `date-time` string, because the generated member schemas drop `@timestampFormat`" is now implemented in two places in this crate.

1. Service-wide, once, at the protocol seam: `EmulatedService` holds a `DateTimeRestJson` and returns it from `override_protocol`, and its own module header states that this covers EVERY timestamp member of the model.

2. Per shape, three more times, by hand: `Schedule` (src/ops/types/shared_types.rs), `OutboundRequest` (src/ops/types/put_outbound_request_batch_types.rs) and `ProfileOutboundRequest` (src/ops/types/put_profile_outbound_request_batch_types.rs) each drop `#[smithy_macros::smithy(shape = ...)]` and hand-write the whole member-schema set, `SerializableStruct` and `DeserializableStruct`, solely to chain `.with_timestamp_format(..)` — the exact call the protocol seam now supplies for them.

The duplication is not inert. Because the derive is gone, each hand-written block also restates the model's constraint traits for the shape's NON-timestamp members from memory — `OutboundRequest$clientToken`'s `@length(0,200)` + `@pattern`, `ProfileOutboundRequest$profileId`'s `@pattern`, `Schedule$refreshFrequency`'s `@length(0,50)` + the ISO-8601 duration `@pattern` — plus the member order, member indices and `@required` handling the derive would read straight out of the model. Each module's own doc admits this is hand maintenance. So a model revision that changes any of those bounds, adds a member, or reorders one silently leaves these three copies behind, while every other shape in `types/` picks the change up from the derive.

The fix is to put `#[smithy_macros::smithy(shape = ...)]` back on the three structs and delete the hand-written schema/codec blocks and the three hand-written `TraitMap` statics: with no format on the member schema, `DateTimeRestJson` supplies `date-time`, which is the same format these blocks declare, so every request parsed and every response rendered is byte-identical and no existing test changes. The per-shape workaround's own removal instruction ("REMOVE this block and put `#[smithy_macros::smithy(shape = ...)]` back on the struct once the codegen learns the trait") is already satisfied in effect by the protocol seam, which does not need the codegen to learn anything.

## Evidence

Side 1 — the service-wide statement, src/service.rs:90-101:

    //! ## The form a timestamp travels in
    //!
    //! Every timestamp member of this model targets one shape, `TimeStamp`, which carries
    //! `@timestampFormat("date-time")` ... so an
    //! instant travels as an RFC 3339 STRING in both directions rather than as the
    //! epoch-seconds number `restJson1` defaults to. The generated member schemas drop that
    //! format, so the codec is taken from the workspace's shared
    //! [`service_common::date_time_json::DateTimeRestJson`], which supplies it at the protocol
    //! seam ... It never overrides a
    //! member that DOES declare a format, so the three shapes whose schemas this crate writes
    //! out by hand — `Schedule` and the two outbound-request batch inputs — keep answering and
    //! parsing exactly as before.

and src/service.rs:301-308:

    fn override_protocol(&self) -> Option<&dyn smithy_server_runtime::ServerHttpProtocol> {
        // Every timestamp member of this model is a `date-time` one, which the generated
        // member schemas do not say, so the codec that reads and writes a body is the
        // shared one that supplies the declared format (see the module header).
        Some(&self.protocol)
    }

Side 2 — the same rule re-implemented per shape. src/ops/types/shared_types.rs:208-220 and 244-258:

    /// `Schedule`, with its schema written out instead of derived.
    ///
    /// WHY it is not `#[smithy_macros::smithy(shape = ...)]` like the shapes beside it:
    /// `startTime` and `endTime` target `TimeStamp`, which the model marks
    /// `@timestampFormat("date-time")` ... and `vendor/smithy-macros` never
    /// chains `.with_timestamp_format(..)` onto a member schema ...
    ...
    // The one call the vendored codegen omits; see the type's docs.
    .with_timestamp_format(::aws_smithy_schema::traits::TimestampFormat::DateTime);

src/ops/types/put_outbound_request_batch_types.rs:9-11 and 29-36:

    //! `OutboundRequest` is the ONE shape here whose schema is written out below rather
    //! than produced by `#[smithy_macros::smithy(shape = ...)]`, and the reason is a single
    //! trait the vendored codegen does not read: `@timestampFormat`.
    ...
    //! This is a PER-SHAPE workaround that has to be kept in step with the model by hand.
    ...
    //! REMOVE this block
    //! and put `#[smithy_macros::smithy(shape = ...)]` back on the struct once the codegen
    //! learns the trait

src/ops/types/put_profile_outbound_request_batch_types.rs:9-18:

    //! `ProfileOutboundRequest` is the one shape here whose schema is written out below
    //! rather than derived, for the same reason as `OutboundRequest` in
    //! `put_outbound_request_batch_types`: its `expirationTime` targets `TimeStamp`, which
    //! the model marks `@timestampFormat("date-time")` ... and `vendor/smithy-macros` never chains
    //! `.with_timestamp_format(..)` onto a member schema

The model constraints those hand copies restate instead of deriving — src/ops/types/put_outbound_request_batch_types.rs:50-67, src/ops/types/put_profile_outbound_request_batch_types.rs:32-60, src/ops/types/shared_types.rs:187-206 — are the model's own (`smithy_query(query="shape", shape="ClientToken")` -> `"length": {"min": 0, "max": 200}`, `"pattern": "^[a-zA-Z0-9_\\-.]*$"`; `shape="ProfileId"` -> `"pattern": "^[a-f0-9]{32}$"`; `shape="Schedule"` -> `refreshFrequency` `"length": {"min": 0, "max": 50}` with the ISO-8601 duration pattern), i.e. exactly what the derive reads for every other shape in `types/`.

Test coverage that must stay green and unchanged: tests/all/schedule_timestamp_precision.rs and tests/all/campaign_schedule_update.rs (the `Schedule` wire form and its millisecond precision), tests/all/instance_onboarding_tags_and_outbound_requests.rs (named by put_outbound_request_batch_types.rs:35-36 as what "pins the wire form"), tests/all/profile_outbound_requests.rs and tests/all/buffered_requests_keep_what_was_submitted.rs (the profile batch's `expirationTime`), and tests/all/validation_refusal_wording.rs:456-476 (the `clientToken` pattern clause of both batches).

## Steps to Reproduce

1. Read src/service.rs:90-101 and src/service.rs:301-308: `override_protocol` installs `DateTimeRestJson`, documented as supplying the declared `date-time` format for EVERY timestamp member of this model because the generated member schemas drop it.
2. Read src/ops/types/shared_types.rs:208-286, src/ops/types/put_outbound_request_batch_types.rs:69-190 and src/ops/types/put_profile_outbound_request_batch_types.rs:62-201: three shapes forgo `#[smithy_macros::smithy(shape = ...)]` and hand-write member schemas, a `SerializableStruct` and a `DeserializableStruct` for the one purpose of chaining `.with_timestamp_format(..)` — the same rule the seam above already applies.
3. Read src/ops/types/put_outbound_request_batch_types.rs:50-67, src/ops/types/put_profile_outbound_request_batch_types.rs:32-60 and src/ops/types/shared_types.rs:187-206: because the derive is gone, each block also restates `ClientToken`'s, `ProfileId`'s and `Iso8601Duration`'s modelled `@length`/`@pattern` by hand, which put_outbound_request_batch_types.rs:29 calls "a PER-SHAPE workaround that has to be kept in step with the model by hand".
4. Confirm the duplication is removable without a wire change: `DateTimeRestJson` "never overrides a member that DOES declare a format" (src/service.rs:98-101), and the format the hand blocks declare is the same `date-time`, so a derived member schema carrying no format is given the identical format by the seam.
5. Restore the derive on the three structs, delete the hand-written schema/codec blocks and the three `TraitMap` statics, and re-run the suites named in the evidence: every response body and every assertion is unchanged.
