// SPDX-License-Identifier: CC0-1.0

//! The in-process emulator this crate's unit tests drive their requests through.
//!
//! Test support only (`#[cfg(test)]`), and the ONE harness every unit test of this crate
//! uses, so no two of them build a router differently. Every request goes over the wire: an
//! `http::Request` is dispatched through the same `MultiServiceRouter` the production router
//! uses, so the restJson1 routing, the deserialization, the constraint refusals this service
//! words ([`crate::service::modelled_refusals`]), the handler and the serialization all run.
//!
//! Entity Resolution is mounted BESIDE Clean Rooms on the one shared engine, because an ID
//! namespace association references a namespace that service owns: the reference a create
//! resolves has to be answerable by the service that holds it, and a test that seeded a copy
//! of that namespace here would prove nothing about the reference resolving.

use std::sync::Arc;

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

/// The region the tests sign for, so the ARNs the services mint are predictable.
pub(crate) const REGION: &str = "us-east-1";

/// The SigV4 signing name Clean Rooms claims its requests by.
pub(crate) const CLEANROOMS: &str = "cleanrooms";

/// The SigV4 signing name Entity Resolution claims its requests by.
pub(crate) const ENTITY_RESOLUTION: &str = "entityresolution";

/// One emulator: the single shared engine behind the router, as the production router
/// builds it.
pub(crate) struct Emulator {
    router: MultiServiceRouter,
    /// The same engine the mounted services hold, so a test can read the store the handlers
    /// wrote.
    engine: Arc<::engine::InMemoryEngine>,
}

impl Emulator {
    /// Mount Clean Rooms and Entity Resolution on one shared engine.
    pub(crate) fn new() -> Self {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            ::service_com_amazonaws_entityresolution_awsveniceservice::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router, engine }
    }

    /// This service's store, as the handlers reach it.
    pub(crate) fn store(&self) -> ::engine::ServiceState<crate::state::CleanRoomsState> {
        crate::state::service_state(&*self.engine).expect("the cleanrooms store")
    }

    /// Dispatch one request to the service `signing_name` claims and return its status and
    /// JSON body (`Value::Null` for an empty body).
    pub(crate) async fn call(
        &self,
        signing_name: &str,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> (u16, Value) {
        let host = format!("{signing_name}.{REGION}.amazonaws.com");
        let payload = body
            .map(|body| serde_json::to_vec(&body).expect("serialize request body"))
            .unwrap_or_default();
        let request = ::http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{path}"))
            .header("host", host)
            // The SigV4 credential scope is the routing key AND the region the ARNs are
            // minted in; signatures are not checked (authentication is off).
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDTESTCLEANROOM/20260101/{REGION}/\
                     {signing_name}/aws4_request, SignedHeaders=host, \
                     Signature=0000000000000000000000000000000000000000000000000000000000000000"
                ),
            )
            .header("content-type", "application/json")
            .body(::bytes::Bytes::from(payload))
            .expect("build request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = response.into_body();
        let json = if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&body).unwrap_or_else(|error| {
                panic!(
                    "{method} {path} -> {status}: body is not JSON ({error}): {}",
                    String::from_utf8_lossy(&body)
                )
            })
        };
        (status, json)
    }

    /// A Clean Rooms request.
    pub(crate) async fn cleanrooms(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> (u16, Value) {
        self.call(CLEANROOMS, method, path, body).await
    }

    /// An Entity Resolution request.
    pub(crate) async fn entity_resolution(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> (u16, Value) {
        self.call(ENTITY_RESOLUTION, method, path, body).await
    }
}

/// The wire error code a failure response carries (`__type` on restJson1).
pub(crate) fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit(['#', ':'])
        .next()
        .unwrap_or("<no __type>")
        .to_string()
}

/// The message a failure response carries. restJson1 serializes the modelled `message`
/// member; an SDK surfaces it as `Message`, so both spellings are accepted here.
pub(crate) fn error_message(body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
        .to_string()
}

/// The string at `pointer` in `body`, or a marker naming what was missing.
pub(crate) fn at<'a>(body: &'a Value, pointer: &str) -> &'a str {
    body.pointer(pointer).and_then(Value::as_str).unwrap_or("<absent>")
}
