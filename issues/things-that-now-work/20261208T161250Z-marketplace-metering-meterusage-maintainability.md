Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: f47883c217b0dd95325d9fd7d0e176ab7303caca

# The "product entitles this customer, or CustomerNotEntitledException" rule is spelled twice, once per handler

_Filed: 2026-12-08T16:12:50Z_
_Operation: MeterUsage | Class: maintainability_

> _Note: this issue was identified against the code base at commit `f47883c217b0dd95325d9fd7d0e176ab7303caca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Two handlers of this crate implement the SAME rule in their own words: resolve the product from `state.products`, test the caller's account against `product.entitled_customers`, and refuse a caller the product does not entitle with `CustomerNotEntitledException` carrying the sentence "Customer {customer} does not have a valid subscription for product {product_code}". `MeterUsage` spells it inline, `RegisterUsage` spells the identical check and the identical `format!` sentence again, so the two copies can drift: a change to the wording, or to what counts as entitled, has to be made in two places and nothing fails if only one is.

The crate already states that this kind of drift is what it wants to prevent, and already single-homes the SIBLING decision of the same two handlers — the `InvalidProductCodeException` wording — in `crate::state::invalid_product_code_message`, whose doc says it exists "so the three operations that resolve a product code cannot word their `InvalidProductCodeException` differently". The very next decision in both handlers (entitlement) has no such home, although it is reached from the same lookup, in the same order, with the same two interpolations.

The fix is the one the crate already uses for its neighbour: one helper in `state.rs` (e.g. a `not_entitled_message(customer, product_code)` beside `invalid_product_code_message`, or a `Product`-level entitlement predicate plus that message) called from both handlers. Every response byte and every existing test stays exactly as it is — both tests assert only the error CODE, never the sentence — so the change is purely a de-duplication.

## Evidence

Copy 1 — `services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/src/ops/meter_usage.rs:317-334`:

    let product = state.products.get(&input.product_code).ok_or_else(|| {
        MeterUsageErrorModeled::InvalidProductCodeException(InvalidProductCodeException {
            message: Some(crate::state::invalid_product_code_message(
                &input.product_code,
            )),
        })
    })?;
    if !product.entitled_customers.contains(&customer) {
        return Err(MeterUsageErrorModeled::CustomerNotEntitledException(
            CustomerNotEntitledException {
                message: Some(format!(
                    "Customer {customer} does not have a valid subscription for product {}",
                    input.product_code
                )),
            },
        )
        .into());
    }

Copy 2 — `.../src/ops/register_usage.rs:249-288` (same lookup, same check, same sentence):

    let product = state.products.get(&input.product_code).ok_or_else(|| {
        RegisterUsageErrorModeled::InvalidProductCodeException(InvalidProductCodeException {
            message: Some(crate::state::invalid_product_code_message(
                &input.product_code,
            )),
        })
    })?;
    ...
    let entitled = product.entitled_customers.contains(&customer);
    ...
            if !entitled {
                return Err(RegisterUsageErrorModeled::CustomerNotEntitledException(
                    CustomerNotEntitledException {
                        message: Some(format!(
                            "Customer {customer} does not have a valid subscription for product {}",
                            input.product_code
                        )),
                    },
                )
                .into());
            }

The crate's own stated single-homing discipline for the neighbouring decision — `.../src/state.rs:117-126`:

    /// What a caller whose request names a product no seller published here is told.
    ///
    /// The one wording for the whole service, so the three operations that resolve a product
    /// code cannot word their `InvalidProductCodeException` differently: the member that named
    /// the product, the code it carried, and the verdict.
    #[must_use]
    pub fn invalid_product_code_message(product_code: &str) -> String {
        format!("ProductCode: {product_code} is invalid")
    }

Test coverage (both assert the error CODE only, so a shared helper leaves them byte-for-byte unchanged):
* `tests/all/metering_loop.rs:939` `register_usage_refuses_unknown_products_versions_and_customers`, lines 960-968: `expect_error(&router, "published product the caller is not entitled to", "RegisterUsage", &json!({"ProductCode": UNSUBSCRIBED_PRODUCT, "PublicKeyVersion": KEY_VERSION_CURRENT}), 400, "CustomerNotEntitledException")`.
* `tests/all/metering_loop.rs:1171` `meter_usage_refuses_what_the_rules_exclude`, lines 1198-1211: `expect_error(&router, "published product the caller is not entitled to", "MeterUsage", &json!({"ProductCode": UNSUBSCRIBED_PRODUCT, ...}), 400, "CustomerNotEntitledException")`.
A repo-wide grep for the sentence (`rg "does not have a valid subscription"`) returns exactly the two handler copies above and no test assertion.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/src/ops/meter_usage.rs` at lines 317-334 and read the product lookup, the `entitled_customers.contains(&customer)` test and the `format!("Customer {customer} does not have a valid subscription for product {}", ...)` sentence.
2. Open `.../src/ops/register_usage.rs` at lines 249-288 and read the same three steps again, spelled out a second time with the identical sentence.
3. Note that the neighbouring refusal of BOTH handlers is already single-homed: `.../src/state.rs:124` `invalid_product_code_message`, documented at `:117-122` as existing so the operations "cannot word their `InvalidProductCodeException` differently".
4. Change the entitlement sentence in one handler only (for example drop the product code from it) and run `cargo test -p service-com-amazonaws-marketplacemetering-awsmpmeteringservice`: the suite still passes, because `tests/all/metering_loop.rs:966` and `:1209` assert only `"CustomerNotEntitledException"`, so the two copies are free to drift apart unnoticed.
