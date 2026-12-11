Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.marketplacemetering#AWSMPMeteringService
Issue-Commit: 6bb77e3661fb40698379e5a948b96bde3956f4e3

# The "ProductCode the catalog does not hold -> InvalidProductCodeException" lookup is spelled four times, twice inside BatchMeterUsage

_Filed: 2026-12-11T11:49:47Z_
_Operation: BatchMeterUsage | Class: maintainability_

> _Note: this issue was identified against the code base at commit `6bb77e3661fb40698379e5a948b96bde3956f4e3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate single-homes the WORDING of `InvalidProductCodeException` (`crate::state::invalid_product_code_message`) but not the DECISION it belongs to: "look the code up in `state.products`, and if the catalog does not hold it answer `InvalidProductCodeException` carrying that sentence" is written out four separate times — twice inside `BatchMeterUsage::handle` alone, once in `MeterUsage::handle`, once in `RegisterUsage::handle`.

The two copies inside `BatchMeterUsage` have ALREADY drifted: the first spells the lookup `!state.products.contains_key(..)` and the second `state.products.get(..).ok_or_else(..)`, and the second can never fire. On the `named_product` path the identical lookup at line 325 already succeeded and nothing writes to `state` in between; on the licensed path `MeteringState::licensed_product` only returns a code for which it checked `self.products.contains_key(&license.product_code)` (`src/state/licenses.rs:98`). So one of the four copies is a dead refusal that no test can reach, which is exactly how copies of one rule rot.

This is the same shape of duplication the crate already removed once for the neighbouring decision: `CustomerNotEntitledException` used to be spelled per handler and now lives in one accessor, `Product::entitlement_refusal`, whose doc calls itself "the one place the `CustomerNotEntitledException` of this service is decided and worded". The product lookup is the sibling decision and has no such accessor.

The fix is a single state accessor (e.g. `MeteringState::published_product(&code) -> Result<&Product, InvalidProductCodeException>`) that the four sites call, with the dead fourth site collapsing into it. No response body, status, error code or message changes, and no existing test changes.

## Evidence

The rule, copy 1 of 4 — `services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/src/ops/batch_meter_usage.rs:325-334`:
```
            if !state.products.contains_key(&named_product_code) {
                return Err(BatchMeterUsageErrorModeled::InvalidProductCodeException(
                    InvalidProductCodeException {
                        message: Some(crate::state::invalid_product_code_message(
                            &named_product_code,
                        )),
                    },
                )
                .into());
            }
```

Copy 2 of 4, in the SAME handler and already spelled differently — `src/ops/batch_meter_usage.rs:426-432`:
```
            let product = state.products.get(&product_code).ok_or_else(|| {
                BatchMeterUsageErrorModeled::InvalidProductCodeException(
                    InvalidProductCodeException {
                        message: Some(crate::state::invalid_product_code_message(&product_code)),
                    },
                )
            })?;
```
This copy is unreachable. Its two feeding paths both pre-check the same map: line 325 above for the `ProductCode` path, and for the licence path `src/state/licenses.rs:95-101`:
```
            let license = self.licenses.get(usage.license_arn?)?;
            if !license.names_customer(usage.customer)
                || !license.active_at(usage.timestamp_secs)
                || !self.products.contains_key(&license.product_code)
            {
                return None;
            }
```

Copy 3 of 4 — `src/ops/meter_usage.rs:317-323`:
```
        let product = state.products.get(&input.product_code).ok_or_else(|| {
            MeterUsageErrorModeled::InvalidProductCodeException(InvalidProductCodeException {
                message: Some(crate::state::invalid_product_code_message(
                    &input.product_code,
                )),
            })
        })?;
```

Copy 4 of 4 — `src/ops/register_usage.rs:265-271`:
```
        let product = state.products.get(&input.product_code).ok_or_else(|| {
            RegisterUsageErrorModeled::InvalidProductCodeException(InvalidProductCodeException {
                message: Some(crate::state::invalid_product_code_message(
                    &input.product_code,
                )),
            })
        })?;
```

The crate already states that this decision must not be able to differ per handler — `src/state.rs:137-147`:
```
/// What a caller whose request names a product no seller published here is told.
///
/// The one wording for the whole service, so the three operations that resolve a product
/// code cannot word their `InvalidProductCodeException` differently
```
and the precedent for hoisting the whole decision (not just the sentence) — `src/state/entitlement.rs:27-33`:
```
    /// The refusal this product owes a caller it does not entitle, and `None` for a caller
    /// it does: the one place the `CustomerNotEntitledException` of this service is decided
    /// and worded.
```

Existing tests that pin every response this touches, and must stay unchanged:
- `tests/all/metering_loop.rs:1114` `register_usage_refuses_unknown_products_versions_and_customers`
- `tests/all/metering_loop.rs:2658` `an_unresolvable_product_code_is_refused_as_a_product_code`
- `tests/all/metering_loop.rs:1346` `meter_usage_refuses_what_the_rules_exclude`
- `tests/all/metering_loop.rs:3869` `a_batch_is_judged_in_the_order_its_identifiers_are_named`

## Steps to Reproduce

1. Open services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/src/ops/batch_meter_usage.rs and read lines 325-334 and 426-432: the same 'unpublished ProductCode -> InvalidProductCodeException(invalid_product_code_message(..))' rule, written twice in one handler with two different lookup spellings.
2. Trace the two paths that reach line 426: the Some(named_product) arm returns the code that already passed contains_key at line 325, and the None arm returns MeteringState::licensed_product, which only yields a code for which src/state/licenses.rs:98 checked products.contains_key — confirming the ok_or_else at 426 is dead.
3. Open src/ops/meter_usage.rs:317-323 and src/ops/register_usage.rs:265-271 for copies 3 and 4 of the same lookup-and-refuse.
4. Compare with src/state/entitlement.rs:27-49, where the sibling decision (CustomerNotEntitledException) was already hoisted into one accessor, Product::entitlement_refusal, and with src/state.rs:137-147, which states the product-code refusal must be single-homed for the whole service.
5. Run `cargo test -p service-com-amazonaws-marketplacemetering-awsmpmeteringservice` and note the four tests listed in the evidence pass before and must pass unchanged after collapsing the four copies into one state accessor.
