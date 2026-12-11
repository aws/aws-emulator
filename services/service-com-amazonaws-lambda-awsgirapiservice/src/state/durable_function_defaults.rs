// SPDX-License-Identifier: CC0-1.0

//! The two settings a function the CREATE configures for DURABLE EXECUTION starts at, where
//! its request states neither of them itself.
//!
//! `DurableConfig` "Enables durable execution for the function", and its `ExecutionTimeout` is
//! "the maximum time (in seconds) that a durable execution can run before timing out. This
//! timeout applies to the entire durable execution, not individual function invocations"
//! (`smithy_query(query="shape", shape="DurableConfig")`, `@range(min: 1, max: 31622400)`).
//! The invocations such an execution is made of are its STEPS, so the per-invocation `Timeout`
//! a durable function starts at is the span its whole execution may take — held to the
//! published function-timeout quota ([`MAX_TIMEOUT_SECONDS`]), which is what an execution
//! timeout above that quota, and a durable configuration naming no timeout at all
//! ([`MAX_DURABLE_EXECUTION_TIMEOUT_SECONDS`]), both come to. RECORDED from AWS's own answers
//! to a `CreateFunction` carrying a `DurableConfig` and no `Timeout`: an execution timeout of
//! 600 seconds answers `Timeout` 600, and one of 900 answers 900.
//!
//! The records such a function writes are STRUCTURED: a durable function whose create states
//! no `LoggingConfig` starts on the JSON log format, so every read of its configuration
//! reports that format with each of the two level filters at its own documented default
//! (`INFO`, applied by [`super::invocation_logs`]), and its runs deliver JSON records under
//! the same reading. RECORDED from the same answer. A function the create does not configure
//! for durable execution starts on neither: it keeps the documented 3-second `Timeout` and no
//! logging configuration at all, which reads back as the plain-text format.
//!
//! NEITHER is re-derived by an UPDATE. A default stands in for a member nobody ever stated,
//! and a function that already exists holds a `Timeout` and a logging configuration that are
//! settled — so `UpdateFunctionConfiguration` changes exactly the members its own request
//! names, and a later change to a function's execution timeout leaves the per-invocation
//! timeout it was created with where it stands.

use super::*;

/// The largest `DurableConfig$ExecutionTimeout` the model admits, in seconds
/// (`@range(min: 1, max: 31622400)`): the span an execution runs under when its function's
/// durable configuration names no timeout of its own.
pub const MAX_DURABLE_EXECUTION_TIMEOUT_SECONDS: i32 = 31_622_400;

/// The `Timeout` a create STORES for the function it is making, in seconds.
///
/// The one the request `stated`, when it stated one; otherwise the span the durable
/// configuration it carries allows an execution, held to [`MAX_TIMEOUT_SECONDS`]; otherwise
/// the documented [`DEFAULT_TIMEOUT_SECONDS`] of a function that runs no durable execution.
#[must_use]
pub fn created_timeout_seconds(stated: Option<i32>, durable: Option<&DurableConfig>) -> i32 {
    if let Some(stated) = stated {
        return stated;
    }
    match durable {
        Some(durable) => durable
            .execution_timeout
            .unwrap_or(MAX_DURABLE_EXECUTION_TIMEOUT_SECONDS)
            .min(MAX_TIMEOUT_SECONDS),
        None => DEFAULT_TIMEOUT_SECONDS,
    }
}

/// The `LoggingConfig` a create STORES for the function it is making.
///
/// The one the request `stated`, when it stated one; otherwise the structured format for a
/// function it configures for durable execution; otherwise none at all, which every read
/// reports as the documented plain-text default ([`super::configured_log_format`]).
#[must_use]
pub fn created_logging_config(
    stated: Option<&LoggingConfig>,
    durable: Option<&DurableConfig>,
) -> Option<LoggingConfig> {
    if let Some(stated) = stated {
        return Some(stated.clone());
    }
    durable.map(|_| LoggingConfig {
        log_format: Some(LOG_FORMAT_JSON.to_string()),
        ..LoggingConfig::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One durable configuration, by the member that matters here.
    fn durable(execution_timeout: Option<i32>) -> DurableConfig {
        DurableConfig {
            execution_timeout,
            ..DurableConfig::default()
        }
    }

    /// RULE: the `Timeout` a create stores is the stated one, else the durable execution
    /// timeout held to the published quota, else the documented default.
    ///
    /// The rows span what the rule generalises over: whether the request states a `Timeout`,
    /// whether it configures durable execution at all, and where the execution timeout sits
    /// against the function-timeout quota — at each published bound of the member
    /// (`@range(min: 1, max: 31622400)`), below the quota, at it, above it, and absent.
    #[test]
    fn a_created_timeout_is_the_stated_one_or_the_durable_default() {
        let rows: Vec<(&str, Option<i32>, Option<DurableConfig>, i32)> = vec![
            ("a function configured for nothing durable", None, None, DEFAULT_TIMEOUT_SECONDS),
            (
                "a stated timeout on a function configured for nothing durable",
                Some(42),
                None,
                42,
            ),
            (
                "a stated timeout stands whatever the durable configuration allows",
                Some(42),
                Some(durable(Some(600))),
                42,
            ),
            (
                "a stated timeout at the published quota",
                Some(MAX_TIMEOUT_SECONDS),
                Some(durable(Some(1))),
                MAX_TIMEOUT_SECONDS,
            ),
            (
                "a durable configuration naming no execution timeout",
                None,
                Some(durable(None)),
                MAX_TIMEOUT_SECONDS,
            ),
            (
                "an execution timeout at the member's floor",
                None,
                Some(durable(Some(1))),
                1,
            ),
            (
                "an execution timeout below the quota",
                None,
                Some(durable(Some(600))),
                600,
            ),
            (
                "an execution timeout at the quota",
                None,
                Some(durable(Some(MAX_TIMEOUT_SECONDS))),
                MAX_TIMEOUT_SECONDS,
            ),
            (
                "an execution timeout one second past the quota",
                None,
                Some(durable(Some(MAX_TIMEOUT_SECONDS + 1))),
                MAX_TIMEOUT_SECONDS,
            ),
            (
                "an execution timeout at the member's ceiling",
                None,
                Some(durable(Some(MAX_DURABLE_EXECUTION_TIMEOUT_SECONDS))),
                MAX_TIMEOUT_SECONDS,
            ),
        ];
        for (case, stated, configured, expected) in rows {
            let actual = created_timeout_seconds(stated, configured.as_ref());
            assert_eq!(
                actual, expected,
                "case {case:?}: expected Timeout {expected}, got {actual}"
            );
        }
    }

    /// One row of the logging table: the case, the configuration a create states, the durable
    /// configuration it carries, and the `LogFormat` the stored configuration then holds.
    type LoggingRow = (
        &'static str,
        Option<LoggingConfig>,
        Option<DurableConfig>,
        Option<String>,
    );

    /// RULE: the `LoggingConfig` a create stores is the stated one, else the structured format
    /// for a durable function and nothing at all for any other.
    ///
    /// The rows span whether the request states a logging configuration, which format it
    /// states, and whether the function is configured for durable execution.
    #[test]
    fn a_created_logging_config_is_structured_for_a_durable_function() {
        let text = LoggingConfig {
            log_format: Some(DEFAULT_LOG_FORMAT.to_string()),
            ..LoggingConfig::default()
        };
        let rows: Vec<LoggingRow> = vec![
            ("a function configured for nothing durable", None, None, None),
            (
                "a durable function whose create states no logging configuration",
                None,
                Some(durable(Some(600))),
                Some(LOG_FORMAT_JSON.to_string()),
            ),
            (
                "a durable function whose create states the plain-text format",
                Some(text.clone()),
                Some(durable(Some(600))),
                Some(DEFAULT_LOG_FORMAT.to_string()),
            ),
            (
                "a function configured for nothing durable that states the plain-text format",
                Some(text),
                None,
                Some(DEFAULT_LOG_FORMAT.to_string()),
            ),
        ];
        for (case, stated, configured, expected) in rows {
            let stored = created_logging_config(stated.as_ref(), configured.as_ref());
            let actual = stored.and_then(|logging| logging.log_format);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected LogFormat {expected:?}, got {actual:?}"
            );
        }
    }
}
