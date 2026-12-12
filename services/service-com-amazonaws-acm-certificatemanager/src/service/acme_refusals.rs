// SPDX-License-Identifier: CC0-1.0

//! How a request to one of this service's ACME operations that broke a rule the model declares
//! is WORDED, which is not how the certificate and tag operations word the same failure.
//!
//! ACM's surface is served by two validation layers, and their refusals differ in one clause:
//! the certificate and tag operations state the input POSITION that failed and nothing of the
//! value that arrived there, while the ACME operations — the managed-ACME-server surface added
//! beside them — are refused by the standard server-side layer in front of them, whose clause
//! QUOTES that value in single quotes ([`super::StatedBy`]). Everything else about the refusal
//! is one rule for both: the same error code and status, the same envelope over the same number
//! of clauses in the same order, the same requirement prose, the same unanchored `@pattern`, and
//! the same reading of a position with no submitted text to state (a blob, a `@sensitive`
//! member) and of a member the request never sent.
//!
//! WHY the choice is taken here. [`super::Service::override_refusal`] is handed the violations
//! and NOT the operation they were found in (`Refusal::Invalid` carries no schema), so the
//! layer cannot be chosen there: the member path alone does not say which layer is serving,
//! because one member name is declared by inputs on both sides of the surface. So each ACME
//! operation is served WRAPPED in [`StatedPerOperation`], which runs the framework's own
//! validating walk against that operation's input schema — the same walk, finding the same
//! violations — and words what it finds in the ACME layer's clause before the centralized walk
//! is reached. An operation this module does not wrap keeps `override_refusal`, which is the
//! certificate surface's wording.
//!
//! The violations come from the tree's shared collecting half
//! (`service_common::validation::refusing_violations`), so this cannot refuse a request the
//! framework's own walk would accept, nor accept one it would refuse; what it adds is each
//! value echo restored to the bytes the caller sent, which is what a quoting clause states.
//! The cost is that a request this wrapper does NOT refuse is read twice, once here and once in
//! the operation's own sequence, because the framework hands no already-built input to an
//! operation.
//!
//! WHAT A QUOTING CLAUSE STATES IS WHAT THE CALLER SENT, AND NOTHING THE WALK WITHHELD. That
//! collecting half puts a withheld value back as the framework's own walk would have stored it,
//! so what keeps material out of a clause is the clause's own reading of a position with no
//! submitted TEXT to state — a blob, which has no text rendering at all, keeps the valueless
//! subject (`super::clause_values`) — plus the fact that this model declares no `@sensitive`
//! member on any ACME operation's INPUT: its one sensitive shape is an ACME account's contact
//! list, which an ACME account is REPORTED with and no request carries. The test below holds
//! the model to that, so a sensitive input member added later fails here rather than reaching a
//! clause. Each quoted value is also bounded by the collecting half's own per-value and
//! per-message ceilings, so no response is sized by the request.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::ProtocolError;
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, OperationRoutingTable, Refused,
    ServerHttpProtocol, Service, Violation,
};
use std::sync::Arc;

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each wrapped in
/// [`StatedPerOperation`] and keyed by its operation shape name — the routing key
/// `ServerProtocol::routing_key` resolves and the generated table is keyed by.
macro_rules! stated_operations {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                stringify!($operation),
                ::std::boxed::Box::new(StatedPerOperation::new(
                    crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                )) as ::std::boxed::Box<dyn ErasedOperation>,
            );
        )+
    };
}

/// Every modelled operation of this service's ACME surface, each wrapped so a request it
/// refuses is worded by the layer that serves that surface, keyed by the routing key the
/// protocol resolves.
///
/// Built from the SAME shared engine the generated entry threads into its own copy of these
/// operations, so a wrapped operation reads and writes the one store.
///
/// The ACME surface is the operations ACM declares on the ACME resources themselves — the
/// endpoint, its external account bindings, its domain validations and the accounts registered
/// with it. The TAG operations are deliberately absent, ACME resource or not: `TagResource`,
/// `UntagResource` and `ListTagsForResource` are certificate-surface operations that happen to
/// address an ACME resource's ARN, and their recorded refusals state the position alone.
pub(super) fn stated_acme_operations<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
) -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    stated_operations!(
        table,
        engine,
        create_acme_domain_validation::CreateAcmeDomainValidation,
        create_acme_endpoint::CreateAcmeEndpoint,
        create_acme_external_account_binding::CreateAcmeExternalAccountBinding,
        delete_acme_domain_validation::DeleteAcmeDomainValidation,
        delete_acme_endpoint::DeleteAcmeEndpoint,
        delete_acme_external_account_binding::DeleteAcmeExternalAccountBinding,
        describe_acme_account::DescribeAcmeAccount,
        describe_acme_domain_validation::DescribeAcmeDomainValidation,
        describe_acme_endpoint::DescribeAcmeEndpoint,
        describe_acme_external_account_binding::DescribeAcmeExternalAccountBinding,
        get_acme_external_account_binding_credentials::GetAcmeExternalAccountBindingCredentials,
        list_acme_accounts::ListAcmeAccounts,
        list_acme_domain_validations::ListAcmeDomainValidations,
        list_acme_endpoints::ListAcmeEndpoints,
        list_acme_external_account_bindings::ListAcmeExternalAccountBindings,
        revoke_acme_account::RevokeAcmeAccount,
        revoke_acme_external_account_binding::RevokeAcmeExternalAccountBinding,
        update_acme_domain_validation::UpdateAcmeDomainValidation,
        update_acme_endpoint::UpdateAcmeEndpoint,
    );
    table
}

/// One modelled ACME operation, served so that a request it refuses is stated the way the layer
/// serving that surface states it: the clause quoting the value as submitted.
///
/// Nothing else is re-implemented. A request this wrapper does not refuse is handed to the
/// generated [`ErasedOperation::run`], which owns deserialize -> validate -> handle ->
/// serialize, telemetry and every modelled error.
pub(super) struct StatedPerOperation<O> {
    operation: O,
}

impl<O> StatedPerOperation<O> {
    /// Wrap one operation, already constructed from the shared engine.
    fn new(operation: O) -> Self {
        Self { operation }
    }
}

/// The ACME layer's answer to every modelled constraint `req` breaks, for the operation `O`:
/// the violations the framework's own walk finds and the wording [`super::constraint_envelope`]
/// gives them under [`super::StatedBy::AcmeSurface`].
///
/// `None` when the request breaks none — and for a failure that is NOT a refusal (a body the
/// codec cannot read at all, a member of the wrong type), which the framework's own walk answers
/// in its own envelope.
fn stated_refusal<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<(Vec<Violation>, Refused)> {
    let violations = ::service_common::validation::refusing_violations::<O>(protocol, req);
    let message =
        super::constraint_envelope(&violations, super::StatedBy::AcmeSurface)?;
    Some((
        violations,
        Refused {
            code: super::VALIDATION_EXCEPTION.to_string(),
            message,
        },
    ))
}

impl<O> ErasedOperation for StatedPerOperation<O>
where
    O: Operation + ErasedOperation,
{
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The definition is read, used and dropped inside each statement:
            // `&dyn ErasedServiceDefinition` is not `Sync`, so holding it across the await
            // below would make this future non-`Send`.
            let refused = stated_refusal::<O>(svc.definition().protocol(), req);
            if let Some((violations, stated)) = refused {
                return svc.definition().refusal_response(
                    ProtocolError::Invalid(violations),
                    Some(stated),
                    req,
                );
            }
            self.operation.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

#[cfg(test)]
mod tests {
    //! The one thing about the wiring above that a wire test cannot see: that the
    //! hand-maintained list of wrapped operations is the WHOLE ACME surface of the model.

    use super::*;

    /// This service's Smithy model, as it ships beside this crate. Read at test time rather
    /// than embedded: no non-test build needs it.
    const MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-acm-certificatemanager.json"
    );

    /// How an ACME operation of this model is named: every operation of that surface carries
    /// this word in its shape name, and no certificate or tag operation does.
    const ACME: &str = "Acme";

    /// RULE applied to the whole surface: every operation the model declares on the ACME
    /// resources is served behind the wrapper that words that surface's refusals, under the
    /// same key the generated routing table is keyed by — and no other operation is, so a
    /// certificate or tag operation keeps the wording its own layer states.
    ///
    /// The names come from the MODEL rather than from a second hand list, so an ACME operation
    /// added to the model and not to the list above fails here instead of silently answering a
    /// refusal in the other layer's clause.
    #[test]
    fn every_modelled_acme_operation_is_served_with_the_acme_layers_refusal_wording() {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: serde_json::Value =
            serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        let operations: Vec<&str> = shapes
            .iter()
            .filter(|(_, shape)| shape["type"] == "operation")
            .filter_map(|(id, _)| id.split('#').nth(1))
            .collect();
        assert!(
            !operations.is_empty(),
            "case setup: the model must declare operations, got {}",
            shapes.len()
        );
        let table = stated_acme_operations(&Arc::new(::engine::InMemoryEngine::new()));
        for operation in operations {
            let acme = operation.contains(ACME);
            assert_eq!(
                table.get(operation).is_some(),
                acme,
                "case {operation:?}: expected it to be served behind the ACME layer's refusal \
                 wording = {acme}"
            );
        }
    }

    /// How a trait is spelled in the model as it ships: the Smithy AST's absolute trait id.
    const SENSITIVE_TRAIT: &str = "smithy.api#sensitive";

    /// Whether `node` — a shape or one of its members — carries the `@sensitive` trait.
    fn is_sensitive(node: &serde_json::Value) -> bool {
        node["traits"]
            .as_object()
            .is_some_and(|traits| traits.contains_key(SENSITIVE_TRAIT))
    }

    /// Every shape and member position reachable from the shape `shape` names, each visited
    /// once: the transitive closure a request can carry a value at, paired with where it was
    /// found so a failure names it.
    fn reachable<'m>(
        shapes: &'m serde_json::Map<String, serde_json::Value>,
        shape: &str,
        seen: &mut Vec<(String, &'m serde_json::Value)>,
    ) {
        let Some(declared) = shapes.get(shape) else {
            return;
        };
        if seen.iter().any(|(id, _)| id == shape) {
            return;
        }
        seen.push((shape.to_string(), declared));
        // A structure's or union's members, and a collection's member, key and value: the
        // positions a request carries values at, each with traits of its own.
        let mut positions: Vec<(String, &serde_json::Value)> = Vec::new();
        if let Some(members) = declared["members"].as_object() {
            positions.extend(
                members
                    .iter()
                    .map(|(name, member)| (format!("{shape}${name}"), member)),
            );
        }
        for step in ["member", "key", "value"] {
            if declared[step].is_object() {
                positions.push((format!("{shape}${step}"), &declared[step]));
            }
        }
        for (at, member) in positions {
            if is_sensitive(member) {
                seen.push((at, member));
            }
            if let Some(target) = member["target"].as_str() {
                reachable(shapes, target, seen);
            }
        }
    }

    /// RULE: no position an ACME operation's INPUT carries a value at is `@sensitive`, which is
    /// what makes the quoting clause of that surface safe to word from the submitted value: the
    /// collecting half restores a value the validating walk withheld, so a sensitive input
    /// member would reach a clause.
    ///
    /// Read off the MODEL over the whole transitive closure of every one of those inputs, so
    /// this is a statement about the service rather than about the members a trace happened to
    /// exercise. A sensitive input member added later fails here, where the remedy is to read
    /// the withholding off the model (as `service_common::sensitive_members` does for another
    /// service) rather than from the violation's own flag.
    #[test]
    fn no_acme_operation_takes_a_sensitive_value_in_its_input() {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: serde_json::Value =
            serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        let mut walked = 0usize;
        for (id, shape) in shapes {
            let acme = id.split('#').nth(1).is_some_and(|name| name.contains(ACME));
            if shape["type"] != "operation" || !acme {
                continue;
            }
            let Some(input) = shape["input"]["target"].as_str() else {
                continue;
            };
            walked += 1;
            let mut seen: Vec<(String, &serde_json::Value)> = Vec::new();
            reachable(shapes, input, &mut seen);
            let marked: Vec<&str> = seen
                .iter()
                .filter(|(_, node)| is_sensitive(node))
                .map(|(at, _)| at.as_str())
                .collect();
            assert!(
                marked.is_empty(),
                "case {id:?}: an ACME input must carry no @sensitive position, got {marked:?}"
            );
        }
        assert!(
            walked > 1,
            "case setup: the model must declare ACME operations with an input, got {walked}"
        );
    }
}
