// SPDX-License-Identifier: CC0-1.0

//! WHERE in an arriving path the modelled `/@connections/{ConnectionId}` binding begins —
//! located ONCE here, with both halves of that one split point handed to the callers that
//! need them.
//!
//! WHY a prefix is there at all: a caller of this API addresses it through the owning API's
//! own invoke endpoint, and "the stage name is typically appended to the API endpoint" (the
//! `Api$ApiEndpoint` doc in the API Gateway V2 model), so AWS serves these operations at
//! `https://{api-id}.execute-api.{region}.amazonaws.com/{stage}/@connections/{id}`. An SDK
//! client is configured with that whole URL — stage path included — as its endpoint and
//! appends the modelled URI to it, so the path that arrives here carries the stage (and,
//! through a custom domain's base-path mapping, whatever segments that mapping adds) in
//! front of the modelled binding.
//!
//! WHY one locating and not two readings of their own: a single request is dispatched on
//! BOTH halves. The prefix names the endpoint the request was addressed through, which is
//! what decides whether that endpoint serves any stage at all
//! ([`super::connections_endpoint`]) and which resource the call is authorized on
//! ([`super::manage_connections_authorization`]); the modelled half is the path the
//! operation is routed and deserialized at. Two copies of the locating step would let a
//! change to it — requiring the hit to fall on a segment boundary, taking the last
//! occurrence rather than the first, treating a non-origin target differently — move one
//! half and not the other, so the gates would be judged on a different split than the serve.
//!
//! Everything before the segment is dropped rather than parsed: the modelled operations take
//! no api or stage member, the `ConnectionId` label is the only path value any of them binds,
//! and a `ConnectionId` is one path segment (a `/` inside it is percent-encoded), so the
//! `@connections` segment occurs exactly once.

use smithy_server_runtime::http;

/// The path segment every modeled operation of this service is bound under:
/// `GetConnection`/`PostToConnection`/`DeleteConnection` all bind
/// `/@connections/{ConnectionId}`
/// (`smithy_query(query="operation", operation="GetConnection,PostToConnection,DeleteConnection")`).
const CONNECTIONS_SEGMENT: &str = "/@connections/";

/// One arriving target with the modelled binding located in it: the two halves of that split
/// point, and the target they were cut out of.
struct ConnectionsBinding {
    /// The arriving target, parsed. Its scheme and authority survive a rewrite to the
    /// modelled path ([`ConnectionsBinding::modeled_target`]).
    addressed: http::Uri,
    /// The invoke path in FRONT of the binding — the deployed stage, or the base path a
    /// custom domain maps. Empty when the target is already addressed at the modelled path.
    prefix: String,
    /// The binding and everything after it, with the arriving query re-attached: the path
    /// the model's own routing table resolves an operation from.
    modeled_path_and_query: String,
}

impl ConnectionsBinding {
    /// The arriving target re-addressed at the modelled path: the invoke-path prefix
    /// dropped, scheme, authority and query verbatim.
    fn modeled_target(&self) -> Option<String> {
        let mut rewritten = http::Uri::builder();
        // Scheme and authority survive the rewrite; an origin-form target carries neither,
        // and the builder then takes the path alone.
        if let Some(scheme) = self.addressed.scheme() {
            rewritten = rewritten.scheme(scheme.clone());
        }
        if let Some(authority) = self.addressed.authority() {
            rewritten = rewritten.authority(authority.clone());
        }
        rewritten
            .path_and_query(self.modeled_path_and_query.clone())
            .build()
            .ok()
            .map(|uri| uri.to_string())
    }
}

/// Locate the modelled binding in `uri` — the ONE place this service decides where it
/// begins. `None` when the target does not parse, carries no path at all, or carries no
/// `@connections` segment.
fn connections_binding(uri: &str) -> Option<ConnectionsBinding> {
    // Parsed with the `http::Uri` parser the crate already depends on, rather than
    // split by hand: the authority (userinfo, port), an absent path and a non-origin
    // target are its rules to know, not this seam's.
    let addressed: http::Uri = uri.parse().ok()?;
    let path_and_query = addressed.path_and_query()?;
    let path = path_and_query.path();
    // The one locating. Both halves below are the two sides of exactly this split point.
    let segment_at = path.find(CONNECTIONS_SEGMENT)?;
    let prefix = path[..segment_at].to_string();
    let query = path_and_query
        .query()
        .map_or_else(String::new, |query| format!("?{query}"));
    let modeled_path_and_query = format!("{}{query}", &path[segment_at..]);
    Some(ConnectionsBinding {
        prefix,
        modeled_path_and_query,
        addressed,
    })
}

/// Rewrite `uri` so its path starts at the modelled `/@connections/{ConnectionId}` binding,
/// dropping the invoke-path prefix in front of it. `None` when the path carries no
/// `@connections` segment, or already begins with it (nothing to strip).
///
/// The empty prefix answering `None` here is a CALLER-side distinction, not a second rule
/// about where the binding is: a target already addressed at the modelled path needs no
/// rewrite, because the generated routing table resolves it as it stands.
pub(super) fn modeled_uri(uri: &str) -> Option<String> {
    let binding = connections_binding(uri)?;
    if binding.prefix.is_empty() {
        // Already the modeled path: the generated routing table resolves it.
        return None;
    }
    binding.modeled_target()
}

/// The invoke-path PREFIX this request carries in front of the modelled
/// `/@connections/{ConnectionId}` binding — the deployed stage, or the base path a custom
/// domain maps — or `None` when the path carries no `@connections` segment at all.
///
/// The empty prefix is the modelled path itself, which is an addressing like any other here:
/// the prefix is what names the STAGE a request was addressed through, and a path carrying no
/// segment in front of the binding names none ([`super::connections_endpoint`]).
pub(super) fn invoke_path_prefix(uri: &str) -> Option<String> {
    Some(connections_binding(uri)?.prefix)
}

#[cfg(test)]
mod tests {
    //! The one rule both readings implement — the two halves are the two sides of ONE
    //! located binding — asserted over a table of arriving targets, and then driven through
    //! the operations that consume each half: the prefix the endpoint and authorization gates
    //! are judged on, and the modelled path the operation is routed and deserialized at.

    use std::any::Any;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, SystemTime};

    use ::service_common::execute_api_connections_endpoint::{AddressedStage, EndpointAuthority};
    use bytes::Bytes;
    use engine::InMemoryEngine;
    use smithy_server_runtime::MultiServiceRouter;

    use super::*;

    /// One arriving target, spelled out as a client sends it.
    struct Target {
        case: &'static str,
        /// The whole target the request is addressed with.
        uri: &'static str,
        /// The invoke path in front of the binding this target carries, or `None` when the
        /// target carries no modelled binding at all.
        prefix: Option<&'static str>,
    }

    /// The table. Its rows differ along everything the locating generalises over: the number
    /// and spelling of the prefix segments, the target form (origin form and the absolute
    /// form a client sends, with and without userinfo and a port), the query string, the
    /// `ConnectionId`'s own spelling including its percent-encoded characters — and the near
    /// misses that carry no binding at all.
    const TARGETS: &[Target] = &[
        Target {
            case: "the modelled path itself, in origin form",
            uri: "/@connections/Lx9ZKcvPmjQCJhA%3D",
            prefix: Some(""),
        },
        Target {
            case: "one stage segment in origin form",
            uri: "/dev/@connections/Lx9ZKcvPmjQCJhA%3D",
            prefix: Some("/dev"),
        },
        Target {
            case: "a stage spelling every character class a stage name allows",
            uri: "https://a1b2c3d4e5.execute-api.us-east-1.amazonaws.com/Stage_name-1\
                  /@connections/0123456789cCQ4A%3D",
            prefix: Some("/Stage_name-1"),
        },
        Target {
            case: "a two-segment base path, as a custom domain mapping serves it",
            uri: "https://sockets.example.com/v1/socket/@connections/zzzzzzzzzzwCzz8%3D",
            prefix: Some("/v1/socket"),
        },
        Target {
            case: "a prefixed target carrying a query string",
            uri: "https://sockets.example.com/prod/@connections/ZZZZZZZZZZYCZZw%3D?trace=1&z=2",
            prefix: Some("/prod"),
        },
        Target {
            case: "the modelled path carrying a query string",
            uri: "https://sockets.example.com/@connections/ZZZZZZZZZZYCZZw%3D?trace=1",
            prefix: Some(""),
        },
        Target {
            case: "an authority carrying userinfo and a port",
            uri: "https://sender@sockets.example.com:8443/beta/@connections/ab%2B%2FefghijwC12Q%3D",
            prefix: Some("/beta"),
        },
        Target {
            case: "a percent-encoded id under a prefix",
            uri: "/prod/@connections/ab%2B%2FefghijwC12Q%3D",
            prefix: Some("/prod"),
        },
        Target {
            case: "the segment misspelled, so no modelled binding",
            uri: "https://sockets.example.com/prod/connections/Lx9ZKcvPmjQCJhA%3D",
            prefix: None,
        },
        Target {
            case: "the collection without an id, so no modelled binding",
            uri: "/prod/@connections",
            prefix: None,
        },
        Target {
            case: "another api's path space",
            uri: "https://sockets.example.com/prod/v2/apis/a1b2c3d4e5",
            prefix: None,
        },
        Target {
            case: "a target that does not parse",
            uri: "http://[not-an-authority/@connections/Lx9ZKcvPmjQCJhA%3D",
            prefix: None,
        },
    ];

    /// RULE: the invoke-path prefix and the modelled path-and-query are the two sides of ONE
    /// split point, so they cover the arriving path-and-query exactly once between them, the
    /// modelled half begins at the binding, and the prefix carries none of it.
    #[test]
    fn the_two_halves_are_the_two_sides_of_one_located_binding() {
        for target in TARGETS {
            let case = target.case;
            let located = connections_binding(target.uri);
            let Some(expected_prefix) = target.prefix else {
                assert!(
                    located.is_none(),
                    "case {case:?}: {:?} carries no modelled binding, so nothing is located, \
                     got a prefix {:?}",
                    target.uri,
                    located.map(|binding| binding.prefix)
                );
                assert!(
                    invoke_path_prefix(target.uri).is_none(),
                    "case {case:?}: {:?} carries no modelled binding, so there is no prefix",
                    target.uri
                );
                assert!(
                    modeled_uri(target.uri).is_none(),
                    "case {case:?}: {:?} carries no modelled binding, so there is nothing to \
                     re-address",
                    target.uri
                );
                continue;
            };
            let binding = located.unwrap_or_else(|| {
                panic!("case {case:?}: {:?} carries the modelled binding", target.uri)
            });

            assert_eq!(
                binding.prefix, expected_prefix,
                "case {case:?}: expected the invoke path {expected_prefix:?} in front of the \
                 binding, got {:?}",
                binding.prefix
            );
            let addressed: http::Uri = target
                .uri
                .parse()
                .unwrap_or_else(|e| panic!("case {case:?}: {:?} parses ({e})", target.uri));
            let arriving = addressed
                .path_and_query()
                .unwrap_or_else(|| panic!("case {case:?}: {:?} carries a path", target.uri))
                .to_string();
            let rejoined = format!("{}{}", binding.prefix, binding.modeled_path_and_query);
            assert_eq!(
                rejoined, arriving,
                "case {case:?}: the two halves must cover the arriving path {arriving:?} \
                 exactly once between them, got {rejoined:?}"
            );
            assert!(
                binding.modeled_path_and_query.starts_with(CONNECTIONS_SEGMENT),
                "case {case:?}: the modelled half begins at the binding, got {:?}",
                binding.modeled_path_and_query
            );
            assert!(
                !binding.prefix.contains(CONNECTIONS_SEGMENT),
                "case {case:?}: the prefix stops where the binding begins, got {:?}",
                binding.prefix
            );

            // The two readings are that one split point, read from either side.
            let prefix_reading = invoke_path_prefix(target.uri);
            assert_eq!(
                prefix_reading.as_deref(),
                Some(expected_prefix),
                "case {case:?}: the prefix reading must answer the located prefix \
                 {expected_prefix:?}, got {prefix_reading:?}"
            );
            let re_addressed = modeled_uri(target.uri);
            if expected_prefix.is_empty() {
                assert!(
                    re_addressed.is_none(),
                    "case {case:?}: a target already at the modelled path needs no rewrite, \
                     got {re_addressed:?}"
                );
                continue;
            }
            let re_addressed = re_addressed.unwrap_or_else(|| {
                panic!("case {case:?}: a prefixed target is re-addressed at the modelled path")
            });
            let rewritten: http::Uri = re_addressed.parse().unwrap_or_else(|e| {
                panic!("case {case:?}: the re-addressed target {re_addressed:?} parses ({e})")
            });
            let rewritten_path = rewritten
                .path_and_query()
                .map(ToString::to_string)
                .unwrap_or_default();
            assert_eq!(
                rewritten_path, binding.modeled_path_and_query,
                "case {case:?}: the re-addressed target carries the modelled half {:?}, got \
                 {rewritten_path:?}",
                binding.modeled_path_and_query
            );
            assert_eq!(
                rewritten.scheme_str(),
                addressed.scheme_str(),
                "case {case:?}: the scheme survives the rewrite, got {:?}",
                rewritten.scheme_str()
            );
            assert_eq!(
                rewritten.authority().map(ToString::to_string),
                addressed.authority().map(ToString::to_string),
                "case {case:?}: the authority survives the rewrite, got {:?}",
                rewritten.authority().map(ToString::to_string)
            );
        }
    }

    /// The invoke paths the end-to-end rows below address, one per form the locating
    /// generalises over: the modelled path itself, one stage segment, a stage using every
    /// character class a stage name allows, and a two-segment custom-domain base path.
    const PREFIXES: [(&str, &str); 4] = [
        ("the modelled path with no invoke prefix", ""),
        ("one deployed stage segment", "/prod"),
        ("a stage of every character class", "/Stage_name-1"),
        ("a two-segment base path", "/v1/socket"),
    ];

    /// The three operations, by the method each is reached with, the payload each sends and
    /// the status each answers a call it serves.
    const OPERATIONS: [(&str, &[u8], u16); 3] =
        [("GET", b"", 200), ("POST", b"push", 200), ("DELETE", b"", 204)];

    /// The endpoint host the rows address.
    const HOST: &str = "a1b2c3d4e5.execute-api.us-east-1.amazonaws.com";

    /// The access key id the rows present: one no store holds a record for, which is the
    /// position the account's own published credential is in.
    const ACCOUNT_KEY_ID: &str = "AKIDEXAMPLE";

    /// What the two gates in front of the connection store were handed, recorded by the
    /// readings installed below — this is how a test sees WHICH prefix each gate judged.
    ///
    /// An installed reading is a plain function, so the record is reached through these two
    /// cells; only [`one_located_binding_is_what_both_gates_judge_and_the_operation_serves`]
    /// touches them.
    static ENDPOINT_PREFIXES: Mutex<Vec<String>> = Mutex::new(Vec::new());
    static RESOLVED_PREFIXES: Mutex<Vec<String>> = Mutex::new(Vec::new());

    /// Everything recorded in `cell`, with the cell left empty for the next call.
    fn drain(cell: &Mutex<Vec<String>>) -> Vec<String> {
        let mut recorded = cell.lock().expect("the recording cell is not poisoned");
        std::mem::take(&mut *recorded)
    }

    /// A reading standing in for the owner of apis and stages: it records the prefix it was
    /// handed and deploys every addressing, so what a row answers is decided by the modelled
    /// half alone.
    fn record_endpoint(_engine: &dyn Any, _host: Option<&str>, prefix: &str) -> EndpointAuthority {
        ENDPOINT_PREFIXES
            .lock()
            .expect("the recording cell is not poisoned")
            .push(prefix.to_string());
        EndpointAuthority::Deployed
    }

    /// The stage resolution beside it, recording the prefix the authorization gate resolved
    /// its resource from.
    fn record_stage(
        _engine: &dyn Any,
        _host: Option<&str>,
        prefix: &str,
    ) -> Option<AddressedStage> {
        RESOLVED_PREFIXES
            .lock()
            .expect("the recording cell is not poisoned")
            .push(prefix.to_string());
        Some(AddressedStage {
            api_id: "a1b2c3d4e5".to_string(),
            region: "us-east-1".to_string(),
            stage_name: prefix.trim_start_matches('/').to_string(),
        })
    }

    /// An engine whose shared cell carries both recording readings — what an emulator with
    /// the owner of apis and stages mounted beside this service looks like.
    fn engine_with_recording_readings() -> Arc<InMemoryEngine> {
        let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
        let cell = crate::state::connections_endpoint_authority(&*engine)
            .expect("the shared cell lives in this engine");
        let mut installed = cell.lock();
        installed.install(record_endpoint);
        installed.install_addressed_stage(record_stage);
        drop(installed);
        engine
    }

    /// A registration instant in the past, so an instant the service writes later is
    /// strictly greater.
    fn connected_at() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000)
    }

    /// `connection_id` as a path SEGMENT carries it: the base64 alphabet's `+` and `/` and
    /// the padding `=` are percent-encoded, which is how a client sends a token holding them.
    fn as_path_segment(connection_id: &str) -> String {
        connection_id
            .replace('%', "%25")
            .replace('+', "%2B")
            .replace('/', "%2F")
            .replace('=', "%3D")
    }

    /// Dispatch one request through the same `MultiServiceRouter` the emulator serves with.
    async fn call(
        engine: &Arc<InMemoryEngine>,
        method: &str,
        path: &str,
        body: Vec<u8>,
    ) -> (u16, Bytes) {
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://{HOST}{path}"))
            .header("host", HOST)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential={ACCOUNT_KEY_ID}/20260101/us-east-1/\
                     execute-api/aws4_request, SignedHeaders=host, Signature=0"
                ),
            )
            .body(Bytes::from(body))
            .expect("the test request is well formed");
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(Arc::clone(engine)));
        let response = router.dispatch(request).await;
        let status = response.status().as_u16();
        (status, response.into_body())
    }

    /// RULE, driven through the operations: for one request, the prefix both gates in front
    /// of the connection store are judged on and the path the operation is routed and
    /// deserialized at are the two halves of ONE located binding — so each gate sees exactly
    /// the invoke path the caller sent, and the operation answers from the connection the
    /// modelled half names.
    #[tokio::test]
    async fn one_located_binding_is_what_both_gates_judge_and_the_operation_serves() {
        for (prefix_case, prefix) in PREFIXES {
            for (method, payload, served_status) in OPERATIONS {
                let engine = engine_with_recording_readings();
                let connection_id = crate::state::connection_id_for(prefix_case.as_bytes());
                assert!(
                    crate::state::register_connection(
                        &*engine,
                        &connection_id,
                        crate::state::Identity {
                            source_ip: "192.0.2.1".to_string(),
                            user_agent: Some("binding/1".to_string()),
                        },
                        connected_at(),
                    ),
                    "case {prefix_case:?}: the registration seam must register \
                     {connection_id:?}"
                );
                let case = format!("{method} through {prefix_case} ({prefix:?})");
                drain(&ENDPOINT_PREFIXES);
                drain(&RESOLVED_PREFIXES);

                let path = format!(
                    "{prefix}{CONNECTIONS_SEGMENT}{}",
                    as_path_segment(&connection_id)
                );
                let (status, body) = call(&engine, method, &path, payload.to_vec()).await;
                assert_eq!(
                    status, served_status,
                    "case {case:?}: the operation is routed at the modelled half of the \
                     binding, so it must answer {served_status}, got {status} {:?}",
                    String::from_utf8_lossy(&body)
                );

                // What the ENDPOINT gate judged: the located prefix, nothing else.
                let judged = drain(&ENDPOINT_PREFIXES);
                assert!(
                    !judged.is_empty(),
                    "case {case:?}: the endpoint gate must be asked about this addressing"
                );
                assert!(
                    judged.iter().all(|seen| seen == prefix),
                    "case {case:?}: the endpoint gate must be judged on the located prefix \
                     {prefix:?}, got {judged:?}"
                );

                // And what the AUTHORIZATION gate resolved its resource from: the same one.
                let resolved = drain(&RESOLVED_PREFIXES);
                assert!(
                    !resolved.is_empty(),
                    "case {case:?}: the authorization gate must resolve a stage for this \
                     addressing"
                );
                assert!(
                    resolved.iter().all(|seen| seen == prefix),
                    "case {case:?}: the authorization gate must resolve its resource from the \
                     located prefix {prefix:?}, got {resolved:?}"
                );

                // The modelled half named the connection the operation acted on.
                match method {
                    "DELETE" => assert!(
                        crate::state::connection(&*engine, &connection_id).is_none(),
                        "case {case:?}: the delete must remove the connection the modelled \
                         half names"
                    ),
                    "POST" => {
                        let stored = crate::state::connection(&*engine, &connection_id)
                            .unwrap_or_else(|| {
                                panic!("case {case:?}: the connection must still exist")
                            });
                        assert_eq!(
                            stored.messages.as_slice(),
                            &[payload.to_vec()],
                            "case {case:?}: the payload must be delivered to the connection \
                             the modelled half names, got {:?}",
                            stored.messages
                        );
                    }
                    _ => assert!(
                        crate::state::connection(&*engine, &connection_id).is_some(),
                        "case {case:?}: the reported connection must still exist"
                    ),
                }
            }
        }
    }

    /// The same one locating decides the REFUSAL: an endpoint reading that deploys no
    /// addressing refuses every prefix with the modelled 403, while the recording reading
    /// above serves them — so the gate is answering about the located prefix and not about
    /// something it read for itself.
    fn deploys_nothing(_engine: &dyn Any, _host: Option<&str>, _prefix: &str) -> EndpointAuthority {
        EndpointAuthority::Undeployed
    }

    #[tokio::test]
    async fn the_prefix_the_endpoint_gate_refuses_is_the_located_one() {
        /// The status the modelled `ForbiddenException` carries (`@httpError(403)`).
        const FORBIDDEN: u16 = 403;

        for (prefix_case, prefix) in PREFIXES {
            let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
            crate::state::connections_endpoint_authority(&*engine)
                .expect("the shared cell lives in this engine")
                .lock()
                .install(deploys_nothing);
            let connection_id = crate::state::connection_id_for(prefix_case.as_bytes());
            assert!(
                crate::state::register_connection(
                    &*engine,
                    &connection_id,
                    crate::state::Identity {
                        source_ip: "192.0.2.2".to_string(),
                        user_agent: Some("binding/2".to_string()),
                    },
                    connected_at(),
                ),
                "case {prefix_case:?}: the registration seam must register {connection_id:?}"
            );

            for (method, payload, _served) in OPERATIONS {
                let case = format!("{method} through {prefix_case} ({prefix:?})");
                let path = format!(
                    "{prefix}{CONNECTIONS_SEGMENT}{}",
                    as_path_segment(&connection_id)
                );
                let (status, body) = call(&engine, method, &path, payload.to_vec()).await;
                assert_eq!(
                    status, FORBIDDEN,
                    "case {case:?}: an endpoint that deploys no addressing refuses the \
                     located prefix with {FORBIDDEN}, got {status} {:?}",
                    String::from_utf8_lossy(&body)
                );
            }
        }
    }
}
