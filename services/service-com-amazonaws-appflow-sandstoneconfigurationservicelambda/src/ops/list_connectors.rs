// SPDX-License-Identifier: CC0-1.0

//! @op ListConnectors
//! Publishes the connectors a caller can build a flow with: the catalog Amazon Web Services
//! PUBLISHES ([`crate::state::managed_connector_catalog`], a property of the service rather than
//! of the account — the connectors it ships under a modelled type as well as the ones it ships
//! as Lambda-provisioned custom connectors of its own) followed by the custom connectors this
//! account registered, read from the store. The answer is paged with `maxResults` and
//! `nextToken`; a request that names no page size is served the whole listing.
//!
//! Reporting only: nothing here writes to the store.
//!
//! The modelled documentation below says this operation "lists only custom connectors
//! registered in this account, not the Amazon Web Services authored connectors". RECORDED
//! behaviour disagrees and is what is served here: an account that has registered nothing is
//! answered with the whole catalog of connectors the provider manages, each stating the
//! provider as its owner and registrar, and no cursor — so a client discovering what it can
//! build a flow with finds the connectors `CreateConnectorProfile` and `CreateFlow` then
//! accept.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `ListConnectors`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-appflow-sandstoneconfigurationservicelambda/smithy-model/com-amazonaws-appflow-sandstoneconfigurationservicelambda.json")
//! ```
//!
//! Returns the list of all registered custom connectors in your Amazon Web Services
//! account. This API lists only custom connectors registered in this account, not the
//! Amazon Web Services authored connectors.
//!
//! ## Input
//!
//! * `maxResults` (MaxResults, range 1..100) — Specifies the maximum number of items that
//!   should be returned in the result set. The default for maxResults is 20 (for all
//!   paginated API operations).
//! * `nextToken` (NextToken, len 0..2048, pattern ^\S+$) — The pagination token for the next
//!   page of data.
//!
//! ## Output
//!
//! * `connectors` (ConnectorList) — Contains information about the connectors supported by
//!   Amazon AppFlow.
//! * `nextToken` (NextToken, len 0..2048, pattern ^\S+$) — The pagination token for the next
//!   page of data. If nextToken=null, this means that all records have been fetched.
//!
//! ## Errors
//!
//! * `InternalServerException` (HTTP 500) — An internal service error occurred during the
//!   processing of your request. Try again later.
//! * `ValidationException` (HTTP 400) — The request has invalid or missing parameters.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `ListConnectorsError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-appflow-sandstoneconfigurationservicelambda.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `ListConnectorsError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.appflow#ListConnectors")]
#[derive(Debug)]
pub enum ListConnectorsErrorModeled {
    InternalServerException(InternalServerException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::list_connectors::ListConnectorsError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type ListConnectorsError = crate::scaffolded::Scaffolded<ListConnectorsErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<ListConnectorsErrorModeled> for ListConnectorsError {
    fn from(modeled: ListConnectorsErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `ListConnectors` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct ListConnectors<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ListConnectors<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ListConnectors<Eng>
{
    type Input = ListConnectorsInput;
    type Output = ListConnectorsOutput;
    type Error = ListConnectorsError;

    const NAME: &'static str = "ListConnectors";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::LIST_CONNECTORS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::LIST_CONNECTORS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        _ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            ListConnectorsErrorModeled::InternalServerException(InternalServerException {
                message: Some("the AppFlow emulator holds no state on this engine".to_string()),
            })
        })?;

        // The cursor names the position the next page starts at. A token this listing did
        // not mint is refused rather than silently served from the beginning, the way every
        // other keyed listing of this service refuses one.
        let start_at = match input.next_token.as_deref() {
            Some(token) => Some(
                crate::state::decode_cursor(crate::state::REGISTERED_CONNECTOR_CURSOR, token)
                    .ok_or_else(|| {
                        ListConnectorsErrorModeled::ValidationException(ValidationException {
                            message: Some(
                                "nextToken is not a cursor this operation issued".to_string(),
                            ),
                        })
                    })?,
            ),
            None => None,
        };

        // Every connector a caller can build a flow with, each beside the position it is
        // ordered and resumed at: the catalog AppFlow MANAGES, which is the same for every
        // account and carries no registration of its own, and then the connectors THIS account
        // registered, reported as the details they were registered with — which is what
        // `DescribeConnector` reports for one too. Both families are bounded (the catalog is a
        // table, the registration slice bounds the store), so naming them all to serve one page
        // is bounded work.
        let store = state.lock();
        let listed: Vec<(String, ConnectorDetail)> = crate::state::managed_connector_catalog()
            .into_iter()
            .enumerate()
            .map(|(index, detail)| (crate::state::managed_connector_position(index), detail))
            .chain(
                store
                    .registered_connectors
                    .iter()
                    .map(|(connector_label, registration)| {
                        (
                            crate::state::registered_connector_position(connector_label),
                            registration.detail.clone(),
                        )
                    }),
            )
            .collect();

        // A request that names no `maxResults` asks for no page at all: recorded behaviour is
        // that the whole listing is served in one answer, with no cursor, where a request that
        // DOES name a page size is served that page and a cursor while connectors are left
        // over. What an unpaged answer may carry is bounded whatever the request says, by the
        // catalog's own length plus the registrations one account's store may hold
        // (`MAX_REGISTERED_CONNECTORS_PER_ACCOUNT`), so no request can ask this to build an
        // answer of its own choosing. The extra entry past the page is the cursor, so a token
        // is issued only when one is actually left over and the last page ends the listing.
        let page_size = match input.max_results {
            Some(max_results) => crate::state::page_size_or(Some(max_results), listed.len()),
            None => listed.len(),
        };
        let page: Vec<(String, ConnectorDetail)> = listed
            .into_iter()
            .filter(|(position, _)| {
                start_at
                    .as_deref()
                    .is_none_or(|start| position.as_str() >= start)
            })
            .take(page_size + 1)
            .collect();
        let next_token = page.get(page_size).map(|(position, _)| {
            crate::state::encode_cursor(crate::state::REGISTERED_CONNECTOR_CURSOR, position)
        });

        let connectors: Vec<ConnectorDetail> = page
            .into_iter()
            .take(page_size)
            .map(|(_, detail)| detail)
            .collect();

        Ok(ListConnectorsOutput {
            connectors: Some(connectors),
            next_token,
        })
    }
}
