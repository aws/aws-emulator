Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 4ee12a5c9d42073e7c18d33cdcb4b4f4d236ed4e

# The dropped @timestampFormat("date-time") correction is hand-rolled in this crate, though service_common already carries it for awsJson1_1

_Filed: 2026-12-08T21:27:29Z_
_Operation: GetAccountActivity | Class: maintainability_

> _Note: this issue was identified against the code base at commit `4ee12a5c9d42073e7c18d33cdcb4b4f4d236ed4e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate compensates for the vendored codegen dropping `smithy.api#timestampFormat` by hand-writing a 258-line macro module (`src/ops/types/date_time_wire.rs`) that re-emits, for two output structures, everything `#[smithy_macros::smithy(shape = ...)]` emits — the per-member schemas, the `SCHEMA` static, the `SerializableStruct` and the `DeserializableStruct` — plus the one `.with_timestamp_format(..)` chain call the codegen omits. Two shapes then carry hand-maintained member lists with hand-written member indices (`get_account_activity_types.rs`, `get_account_plan_state_types.rs`).

`services/common/src/date_time_json.rs` — a module of a crate this crate already depends on — exists for exactly this rule, states that it is the ONE place it should live, and ships a constructor that wraps the very protocol this service's `override_protocol` already returns (`AwsJson11()`). Adopting `DateTimeAwsJson::aws_json_1_1()` in `EmulatedService::new` lets the two output shapes go back to the derive, deletes the hand-rolled macros and the hand-maintained member-index tables, and removes the risk that those tables drift from the model's member order (a wrong index silently mis-serializes a member, which nothing but a wire test would catch).

The condition the shared module names for `DateTimeMembers::Every` is the condition this crate's own module header asserts: every `Timestamp` member of this model declares `date-time`. Responses are unchanged — both paths write an RFC 3339 string and the shared default (`FractionalSeconds::Canonical`) renders digits only where the instant has them, while every instant this service stores comes from `DateTime::from_secs` — and no input shape of this service carries a timestamp member, so the read side is unaffected.

## Evidence

The shared statement of the rule, in a crate already in this crate's dependencies:
- `services/common/src/date_time_json.rs:3`: "//! How a JSON service carries a TIMESTAMP whose model declares the `date-time` form, for every service of that class — so two of them cannot answer one instant differently."
- `services/common/src/date_time_json.rs:24`: "//! The structural fix belongs in that codegen, which a service crate cannot edit (`vendor/` is read-only), and the alternative on the service side is to hand-write the schema and the codec of every structure that holds a timestamp. So the correction lives here once, at the protocol seam `service.rs` already owns."
- `services/common/src/date_time_json.rs:99`: "//! Those copies are to be MIGRATED onto this module ... Nothing new should inline the rule again — call this module."
- `services/common/src/date_time_json.rs:44`: "//! A service EVERY timestamp member of whose model declares `date-time` ... takes [`DateTimeMembers::Every`], which the no-argument constructors select."
- `services/common/src/date_time_json.rs:861`: "pub fn aws_json_1_1() -> Self { Self::with_inner(::aws_smithy_schema_server::AwsJson11(), DateTimeMembers::Every) }" — documented at :856 as "The correction over the framework's own `awsJson1_1` ... the protocol id, the routing key (the `X-Amz-Target` suffix), the media type and the error envelope are then `awsJson1_1`'s."

The hand-rolled copy in this crate:
- `services/service-com-amazonaws-freetier-awsfreetierservice/src/ops/types/date_time_wire.rs:26`: "//! `vendor/` is read-only from inside the emulator, so the fix lives here: the macros below emit, for one structure, exactly what `#[smithy_macros::smithy(shape = ...)]` emits — one `M_<MEMBER>` member schema per member (index = that member's position in the model's member list), the `SCHEMA` naming them in that order, the `<SHAPE>_SCHEMA` static, and the `SerializableStruct`/`DeserializableStruct` pair — plus the one chain call the codegen omits"
- `.../src/ops/types/date_time_wire.rs:6`: "//! Every `Timestamp` member of this service carries `@timestampFormat(\"date-time\")`" — the exact precondition for `DateTimeMembers::Every`
- `.../src/ops/types/date_time_wire.rs:105`: ".with_timestamp_format(::aws_smithy_schema::traits::TimestampFormat::DateTime)" — "// The one call the vendored codegen omits"
- `.../src/ops/types/get_account_activity_types.rs:41`-`:74`: `freetier_schema_and_codec!(GetAccountActivityOutput, ... (M_EXPIRES_AT, expires_at, "expiresAt", 7, opt, date_time), (M_STARTED_AT, started_at, "startedAt", 8, opt, date_time), (M_COMPLETED_AT, completed_at, "completedAt", 9, opt, date_time),)` — a hand-maintained member list with hand-written indices
- `.../src/ops/types/get_account_plan_state_types.rs:34`-`:76`: the second such block, `(M_ACCOUNT_PLAN_EXPIRATION_DATE, account_plan_expiration_date, "accountPlanExpirationDate", 4, opt, date_time)`

The seam the shared module plugs into is already this service's:
- `.../src/service.rs:214`: "protocol: aws_smithy_schema_server::rpc::AwsJson11()," — the identical inner protocol `DateTimeAwsJson::aws_json_1_1()` wraps, returned from `override_protocol` at `.../src/service.rs:415`: "Some(&self.protocol)"
- `.../Cargo.toml:17`: "service-common = { path = \"../common\" }" — the crate holding `date_time_json` is already a dependency

Test coverage that must stay green and unchanged:
- `.../tests/all/date_time_wire_form.rs:5`: "//! RULE: a structure member the model marks `@timestampFormat(\"date-time\")` travels on" — with `the_plan_expiration_date_is_an_rfc_3339_string_naming_the_stored_instant` (:86) and `every_activity_date_time_member_is_an_rfc_3339_string_naming_the_stored_instant` (:123), both asserting the RFC 3339 string names the stored instant.
- `.../src/ops/types/date_time_wire.rs:56`: "`tests/all/date_time_wire_form.rs` pins the wire form, so it fails if the format does not reach the wire."

## Steps to Reproduce

1. Read `services/common/src/date_time_json.rs` lines 1-100 and 807-877: the module states it is the one place the dropped `@timestampFormat("date-time")` correction lives ("Nothing new should inline the rule again — call this module") and exposes `DateTimeAwsJson::aws_json_1_1()`, which wraps `::aws_smithy_schema_server::AwsJson11()` with `DateTimeMembers::Every`.
2. Read `services/service-com-amazonaws-freetier-awsfreetierservice/src/ops/types/date_time_wire.rs`: the same correction is re-implemented here as five `macro_rules!` that re-emit the schema, serializer and deserializer the derive already emits, plus the one `with_timestamp_format` call.
3. Read `services/service-com-amazonaws-freetier-awsfreetierservice/src/service.rs:214`: this service already builds `aws_smithy_schema_server::rpc::AwsJson11()` and returns it from `override_protocol`, i.e. the exact protocol the shared constructor wraps.
4. Read `Cargo.toml:17`: `service-common` is already a dependency, so the replacement needs no new crate.
5. Confirm the two consumers of the hand-rolled macro are output-only shapes (`get_account_activity_types.rs:41`, `get_account_plan_state_types.rs:34`) with hand-written member indices that must be kept in step with the model's member order by review alone.
