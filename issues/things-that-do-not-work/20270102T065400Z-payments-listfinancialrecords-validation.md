Issue-Severity: LOW
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.payments#AWSPayments
Issue-Commit: 26c32d7c2e171f1f746f0cc67b7d3a88766a8c0e

# wire_enums declares ALL out of model order although its own doc says "in model order", so a handler-stated enum value set can disagree with the gate's

_Filed: 2027-01-02T06:54:00Z_
_Operation: ListFinancialRecords | Class: validation_

> _Note: this issue was identified against the code base at commit `26c32d7c2e171f1f746f0cc67b7d3a88766a8c0e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::wire_enums` is the crate's single home for the model's `enum` shapes, and the macro that generates each one documents the constant it emits as "Every member the model declares, in model order". Six of the fourteen enums are NOT in the model's declared order — they are alphabetised by Rust variant name — so the constant does not have the property its own doc asserts.

This is not cosmetic, because `ALL` is fed into an order-sensitive derivation. `ListFinancialRecords` refuses an unreadable `types` / `settlementStatuses` member with `refusals::enum_value_set(FinancialRecordType::ALL)` / `(SettlementStatus::ALL)`, and `enum_value_set` passes that slice to `service_common::validation_message::hashed_enum_order`, whose contract is explicitly that the declared order decides the listing for values that share a bucket ("It is the type's up to the chain order of values that COLLIDE, which follows the order they were declared in"). The gate layer (`service::validation::stated_requirement`) feeds the SAME function the order the generated schema carries, which IS the model's order. `refusals::enum_value_set` claims the two therefore "state one wording and one order" — an invariant that holds today only because none of the diverging, refusal-used enums happens to have a bucket collision. `FinancialRecordStatus` both diverges (model `OUTSTANDING, PROCESSING, SETTLED, CANCELED`; crate `Canceled, Outstanding, Processing, Settled`) and collides (`SETTLED` and `CANCELED` both land in bucket 25 under the documented 31-based hash mod 32), so the divergence already produces a different listing for that type; it is not reached today only because `FinancialRecordStatus` is an output-only member. Any future input member typed by one of the six diverging enums, or any model revision that introduces a collision in `FinancialRecordType`/`SettlementStatus`, silently makes the handler's refusal list its values in an order the gate's refusal for the same type would not.

## Evidence

THE CRATE'S OWN DOC — `services/service-com-amazonaws-payments-awspayments/src/state/wire_enums.rs:23-25`:

```rust
        impl $name {
            /// Every member the model declares, in model order.
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];
```

and the file header, `wire_enums.rs:5-6`: "Every member list below is copied from this service's Smithy model; see the doc comment on each enum for the `smithy_query` call that produced it."

THE CODE UNDER IT — six lists are not the model's order. `smithy_query(query="shape", shape=...)` reports:

* `FinancialRecordStatus` -> `"values": ["OUTSTANDING", "PROCESSING", "SETTLED", "CANCELED"]`, but `wire_enums.rs:138-143`:
  ```rust
    FinancialRecordStatus {
        Canceled => "CANCELED",
        Outstanding => "OUTSTANDING",
        Processing => "PROCESSING",
        Settled => "SETTLED",
    }
  ```
* `FinancialRecordType` -> `"values": ["INVOICE", "CREDIT_MEMO"]`, but `wire_enums.rs:116-119`: `CreditMemo => "CREDIT_MEMO", Invoice => "INVOICE"`
* `SettlementStatus` -> `"values": ["OPEN", "CLOSED"]`, but `wire_enums.rs:127-130`: `Closed => "CLOSED", Open => "OPEN"`
* `PaymentInstrumentStatus` -> `"values": ["ACTIVE", "PENDING_SETUP", "SETUP_IN_PROGRESS", "INVALID"]`, but `wire_enums.rs:68-73`: `Active, Invalid, PendingSetup, SetupInProgress`
* `CardBrand` -> `"values": ["VISA", "MASTERCARD", "AMEX", "DISCOVER", "JCB", "RUPAY", "CHINA_UNIONPAY"]`, but `wire_enums.rs:80-88`: `Amex, ChinaUnionpay, Discover, Jcb, Mastercard, Rupay, Visa`
* `LineOfBusiness` -> `"values": ["AWS_CLOUD_SERVICES", "PROSERVE_MARKETING_AND_TRAINING", "AWS_MARKETPLACE"]`, but `wire_enums.rs:177-181`: `AwsCloudServices, AwsMarketplace, ProserveMarketingAndTraining`

WHY THE ORDER MATTERS — `services/service-com-amazonaws-payments-awspayments/src/state/refusals.rs:140-147`:

```rust
/// `ValidationExceptionField$message` for a member carrying a value outside the set
/// the enum the model types it as declares.
///
/// `declared` is that enum's members, in the order the model declares them; the SET is
/// listed in the order this service's front door walks its table of those values
/// ([`service_common::validation_message::hashed_enum_order`]), and the sentence is the
/// framework's own ([`service_common::validation_message::requirement`]) — so a refusal a
/// handler words and one the request gate words state one wording and one order.
```

— the doc says `declared` is "in the order the model declares them", which for six types it is not.

THE ORDER-SENSITIVE CONSUMER — `services/common/src/validation_message.rs:1099-1106`:

```rust
pub fn hashed_enum_order<S: AsRef<str>>(declared: &[S]) -> Vec<&str> {
    // The given order reversed FIRST, so the stable sort below leaves two values that
    // share a bucket in that reverse order: the chain is read from the head each value was
    // pushed onto.
    let mut stated: Vec<&str> = declared.iter().rev().map(AsRef::as_ref).collect();
    stated.sort_by_key(|value| enum_value_bucket(value));
    stated
}
```

and `services/common/src/validation_message.rs:1061-1063`: "It is the type's up to the chain order of values that COLLIDE, which follows the order they were declared in, so a model revision that reorders a type's declaration moves the stated set only where two of its values share a bucket."

THE CALL SITES that feed the hand-written order — `src/ops/list_financial_records.rs:288-309`:

```rust
        for wire in &input.types {
            match FinancialRecordType::from_wire(wire) {
                Some(kind) => types.push(kind),
                None => return Err(unreadable_member("types", FinancialRecordType::ALL)),
            }
        }
...
                        None => {
                            return Err(unreadable_member(
                                "settlementStatuses",
                                SettlementStatus::ALL,
                            ))
                        }
```

while the gate feeds the GENERATED schema's order — `src/service/validation.rs:206-216` (`stated_requirement`), reached from `refusing_violations::<Op>`, which "runs the framework's own deserializer and `constraints::validate` over the built input" (`src/service/validation.rs:18-21`).

TEST COVERAGE — the only pinned enum listing is `BalanceType`, whose crate order happens to match the model (`tests/all/payments_harness.rs:231-232`, `BALANCE_TYPE_SET`); no test asserts that `wire_enums::*::ALL` is the model's order, and `src/service/validation.rs:290-297` re-states `BalanceType`'s members by hand rather than reading `BalanceType::ALL`, so the divergence is unpinned in both directions.

## Steps to Reproduce

1. Run `smithy_query(query="shape", shape="FinancialRecordStatus,FinancialRecordType,SettlementStatus,PaymentInstrumentStatus,CardBrand,LineOfBusiness")` against `services/service-com-amazonaws-payments-awspayments/smithy-model/com-amazonaws-payments-awspayments.json` and record each `values` array.
2. Open `services/service-com-amazonaws-payments-awspayments/src/state/wire_enums.rs` and compare each `wire_enum! { ... }` body against that array: six of them list the members in a different order from the model.
3. Read `wire_enums.rs:24` — `/// Every member the model declares, in model order.` — the doc on the `ALL` constant those bodies generate. The constant does not have that property.
4. Follow `ALL` into a refusal: `src/ops/list_financial_records.rs:291` passes `FinancialRecordType::ALL` to `unreadable_member` -> `refusals::enum_value_set` (`src/state/refusals.rs:148-161`) -> `service_common::validation_message::hashed_enum_order`.
5. Read `services/common/src/validation_message.rs:1100-1105`: the given order is reversed before a STABLE sort by bucket, so the declared order decides the relative order of any two values sharing a bucket.
6. Confirm the divergence already changes the derivation for at least one type: under the documented 31-based hash mod 32 (`validation_message.rs:1114-1119`), `SETTLED` and `CANCELED` both fall in bucket 25, so the model order `[OUTSTANDING, PROCESSING, SETTLED, CANCELED]` yields `PROCESSING, CANCELED, SETTLED, OUTSTANDING` while the crate's order `[Canceled, Outstanding, Processing, Settled]` yields `PROCESSING, SETTLED, CANCELED, OUTSTANDING`.
7. Note `src/state/refusals.rs:145-147`, which asserts a handler-worded refusal and a gate-worded refusal "state one wording and one order" — an invariant that cannot hold for a type whose crate order diverges from the model order and whose values collide.
