// SPDX-License-Identifier: CC0-1.0

//! WHO may create, update or delete a service-linked configuration recorder — the
//! caller-identity rule the service-linked recorder management surface is served behind.
//!
//! A service-linked configuration recorder belongs to the Amazon Web Services service it
//! is linked to rather than to the account: "The configuration recorder's `name`,
//! `recordingGroup`, `recordingMode`, and `recordingScope` is set by the service that is
//! linked to the configuration recorder", and the operations that bring one into being or
//! take it away are that service's to call —
//! `smithy_query(query="doc", shape="PutThirdPartyServiceLinkedConfigurationRecorder")`
//! states it for the whole surface: "This operation can only be called by the Amazon Web
//! Services service linked to the configuration recorder. Customers cannot call this
//! operation directly. Only the linked Amazon Web Services service can create or update
//! the service-linked configuration recorder." Recorded behaviour shows the same refusal
//! on the two operations whose own documentation leaves it unsaid.
//!
//! So each of those operations asks ONE question before it writes or removes anything:
//! was this request made BY the service the recorder is linked to
//! ([`called_by_the_linked_service`])? A request a client made itself was not, and is
//! refused with [`SERVICE_LINKED_RECORDER_MANAGEMENT_DENIED_MESSAGE`], leaving the store
//! exactly as it was.
//!
//! A service of this emulator making a call for a caller states which service it is on the
//! request itself (`::service_common::invoking_service`), which nothing a client sends can
//! carry — so the statement cannot be forged by a client on any socket, with any
//! credential, which is what makes this gate an authorization boundary rather than a
//! parameter.

/// How Config refuses a create, update or delete of a service-linked configuration
/// recorder asked for by anyone but the Amazon Web Services service that recorder is
/// linked to.
///
/// RECORDED behaviour: FIXED text stating the rule — the surface is managed by an
/// authorized Amazon Web Services service and by nobody else — with no part of the request
/// in it. Neither the service principal the caller sent nor the recorder it named appears:
/// what is wrong is WHO made the call, which no value of the request names.
pub const SERVICE_LINKED_RECORDER_MANAGEMENT_DENIED_MESSAGE: &str =
    "The service-linked configuration recorder can only be managed by an authorized AWS service.";

/// Whether the request being served was made by the Amazon Web Services service
/// `service_principal` names — the service a recorder is linked to, which is the only
/// caller that may create, update or delete it.
///
/// True only for a request ANOTHER SERVICE of this emulator made while carrying out a
/// caller's own call, stating itself as that service
/// (`::service_common::invoking_service::stamp`). A request that arrived over a socket
/// carries no such statement, whatever it is signed with, so a client calling the API
/// directly is never the linked service.
pub fn called_by_the_linked_service(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    service_principal: &str,
) -> bool {
    ::service_common::invoking_service::invoking_service(ctx.parts())
        .is_some_and(|invoking| invoking.principal == service_principal)
}

#[cfg(test)]
mod tests {
    use ::service_common::invoking_service::InvokingService;

    /// Whether a request carrying `stated` as its invoking service was made by
    /// `service_principal`, asked the way the handlers ask it — of the request's own parts,
    /// which is all [`super::called_by_the_linked_service`] reads.
    fn called_by(stated: Option<&str>, service_principal: &str) -> bool {
        let mut builder = ::http::Request::builder().method("POST").uri("/");
        if let Some(principal) = stated {
            builder = builder.extension(InvokingService {
                principal: principal.to_string(),
                acting_as: None,
            });
        }
        let (parts, ()) = builder.body(()).expect("a well-formed request").into_parts();
        ::service_common::invoking_service::invoking_service(&parts)
            .is_some_and(|invoking| invoking.principal == service_principal)
    }

    /// Only the service a recorder is linked to is that service: a call a client made
    /// itself, and a call ANOTHER service made, are both somebody else. The rows differ
    /// along who made the call.
    #[test]
    fn only_the_linked_service_is_the_linked_service() {
        let linked = crate::state::SERVICE_LINKED_PRINCIPALS[0];
        for (case, stated, expected) in [
            ("a client calling the API itself", None, false),
            ("the service the recorder is linked to", Some(linked), true),
            (
                "another service of this emulator",
                Some("cloudformation.amazonaws.com"),
                false,
            ),
            (
                "the same service named by another principal of its own",
                Some(crate::state::SERVICE_LINKED_PRINCIPALS[1]),
                false,
            ),
        ] {
            let actual = called_by(stated, linked);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected called_by_the_linked_service to be {expected}, \
                 got {actual}"
            );
        }
    }
}
