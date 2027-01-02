// SPDX-License-Identifier: CC0-1.0

//! The headers a gateway PROPAGATES to a target, which ones it may propagate, and how a
//! target reached by an INVOCATION is handed them.
//!
//! # Which headers travel
//!
//! A target states the headers the gateway may carry forward to it, and beyond the credential
//! below nothing else travels: `metadataConfiguration` is the "Configuration for HTTP header
//! and query parameter propagation between the gateway and target servers", and its
//! `allowedRequestHeaders` is "A list of HTTP headers that are allowed to be propagated from
//! incoming client requests to the target" (`smithy_query query="doc"
//! shape=MetadataConfiguration`). So the propagated set is the request's own headers — the
//! caller's, with every header a REQUEST interceptor set over them
//! ([`super::interceptors::InterceptedRequest::carried_headers`]) — narrowed to the names that
//! list admits, and a target that lists none has nothing propagated to it. Matching is
//! case-insensitive, because an HTTP header name is.
//!
//! The one header that travels whatever the list says is the CREDENTIAL the call carries for
//! the target ([`CREDENTIAL_HEADER`]). It is not a header "from incoming client requests" at
//! all: the caller's own credential is withheld from everything this surface hands
//! configuration-named code (`super::WITHHELD_FROM_INTERCEPTORS`), so the value in hand is the
//! one a REQUEST interceptor minted or rewrote FOR this target, and handing the target the
//! credential an interceptor produced for it is what that interceptor was run for.
//!
//! # How a target reached by an invocation is handed them
//!
//! A target reached by an HTTP REQUEST observes a propagated header as a request header of
//! that request ([`super::interceptors::set_interceptor_headers`]). A target reached by an
//! INVOCATION has no request of its own, and the model says where the gateway puts them
//! instead: "The gateway adds propagated headers and query parameters to the context object
//! as the `bedrockAgentCorePropagatedHeaders` and `bedrockAgentCorePropagatedQueryParameters`
//! fields" (`smithy_query shape=McpLambdaTargetConfiguration`, member
//! `propagatedHeadersEncoding`) — so they travel as ONE field of the invocation's client
//! context, named [`PROPAGATED_HEADERS_CONTEXT_KEY`], rather than as a field per header: a
//! header named like one of the gateway's own context fields is then a header, and the
//! function reads the propagated set as the one object it is.
//!
//! How that field is ENCODED is the target's own choice (`propagatedHeadersEncoding`,
//! `JSON_NESTED | JSON_STRING`): a nested JSON object by default, and the serialized JSON text
//! of that object for a function whose runtime parses the field into a typed object of its
//! own. Both carry the same object, so what a target chooses is the SPELLING and never the
//! content. The NAMES are carried in lower case, because a header name is case-insensitive and
//! a function reading one out of the object has to find it however the header was stated.

use ::serde_json::{Map, Value};

use crate::ops::types::{McpTargetConfiguration, TargetConfiguration};
use crate::state;

/// The `clientContext.custom` field a gateway adds the headers it propagates to a Lambda
/// target under (the module's own documentation quotes the model's sentence).
pub const PROPAGATED_HEADERS_CONTEXT_KEY: &str = "bedrockAgentCorePropagatedHeaders";

/// The encoding that states the field as "a string that contains the serialized JSON object"
/// (`smithy_query shape=PropagatedHeadersEncoding`), which is what a strongly typed runtime
/// parses into an object of its own. Every other value — `JSON_NESTED` and the target that
/// states none, which the model documents as `JSON_NESTED` — carries the object itself.
const JSON_STRING: &str = "JSON_STRING";

/// The header a call's credential for the target travels in, which is propagated whatever the
/// target's list admits (the module's own documentation says why).
const CREDENTIAL_HEADER: &str = "authorization";

/// What one target states about the headers the gateway propagates to it: which of them may
/// travel, and how the invocation's client context carries them.
#[derive(Debug, Clone, Default)]
pub struct Propagation {
    /// The header names the target admits, in lower case
    /// (`MetadataConfiguration$allowedRequestHeaders`). EMPTY for a target that states none,
    /// which admits no header: the list is what a propagated header has to be named in.
    allowed: Vec<String>,
    /// The encoding the target states for the field
    /// (`McpLambdaTargetConfiguration$propagatedHeadersEncoding`), or `None` where it states
    /// none.
    encoding: Option<String>,
}

impl Propagation {
    /// What `target` states: the headers it admits and the encoding it asks for.
    pub fn of(target: &state::GatewayTargetRecord) -> Self {
        let allowed = target
            .metadata_configuration
            .as_ref()
            .and_then(|metadata| metadata.allowed_request_headers.as_ref())
            .map(Vec::as_slice)
            .unwrap_or_default();
        Self::stating(
            allowed.iter().map(String::as_str),
            encoding_of(&target.target_configuration),
        )
    }

    /// The policy admitting `allowed` under `encoding`, with every admitted name normalised to
    /// the lower case a header name is matched by — the one construction of a policy, so what
    /// a target states and what this reads can never be two different readings.
    fn stating<'a>(
        allowed: impl IntoIterator<Item = &'a str>,
        encoding: Option<&str>,
    ) -> Self {
        Self {
            allowed: allowed
                .into_iter()
                .map(|name| name.trim().to_ascii_lowercase())
                .collect(),
            encoding: encoding.map(str::to_string),
        }
    }

    /// Whether the target admits a header of this name, case-insensitively — which the
    /// credential header always is.
    fn admits(&self, name: &str) -> bool {
        let name = name.to_ascii_lowercase();
        name == CREDENTIAL_HEADER || self.allowed.contains(&name)
    }

    /// The headers of `carried` this target admits, under their lower-case names.
    fn admitted(&self, carried: &Map<String, Value>) -> Map<String, Value> {
        carried
            .iter()
            .filter(|(name, _)| self.admits(name))
            .map(|(name, value)| (name.to_ascii_lowercase(), value.clone()))
            .collect()
    }

    /// Add to the `custom` of a target invocation's client context the headers of `carried`
    /// the gateway propagates to this target, encoded as it states.
    ///
    /// A call with NO propagated header adds no field: the field is the set of headers the
    /// gateway carried forward, and a call where it carried none has none to state.
    pub fn set_propagated_headers(
        &self,
        custom: &mut Map<String, Value>,
        carried: &Map<String, Value>,
    ) {
        let admitted = self.admitted(carried);
        if admitted.is_empty() {
            return;
        }
        let carried = Value::Object(admitted);
        let field = match self.encoding.as_deref() {
            Some(JSON_STRING) => Value::String(carried.to_string()),
            _ => carried,
        };
        custom.insert(PROPAGATED_HEADERS_CONTEXT_KEY.to_string(), field);
    }
}

/// The encoding `configuration` states for the headers a gateway propagates to it, or `None`
/// where it states none — which the model answers for: "If you don't specify a value, the
/// gateway uses `JSON_NESTED`" (`McpLambdaTargetConfiguration$propagatedHeadersEncoding`).
///
/// `None` as well for every target shape that is not a Lambda one: no other configuration
/// carries the member, and no other target is reached by an invocation.
fn encoding_of(configuration: &TargetConfiguration) -> Option<&str> {
    match configuration {
        TargetConfiguration::Mcp(McpTargetConfiguration::Lambda(lambda)) => {
            lambda.propagated_headers_encoding.as_deref()
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::serde_json::json;

    /// One propagation policy, as a target states it: built by the very reading the target's
    /// own configuration is read by ([`Propagation::of`]).
    fn propagation(allowed: &[&str], encoding: Option<&str>) -> Propagation {
        Propagation::stating(allowed.iter().copied(), encoding)
    }

    /// The headers a row carries, as the request holds them.
    fn headers(stated: Value) -> Map<String, Value> {
        stated
            .as_object()
            .expect("a row's headers are an object")
            .clone()
    }

    /// RULE: the call's credential and the headers the target's allow-list names travel, and
    /// nothing else does; they travel as ONE field, carrying the object itself under every
    /// encoding but `JSON_STRING`, which carries its serialized text.
    #[test]
    fn the_field_carries_the_admitted_headers_under_the_stated_encoding() {
        let carried = headers(json!({
            "authorization": "Bearer minted",
            "x-tenant": "acme",
            "x-unlisted": "left behind",
        }));
        // (case, the names the target admits, the encoding it states, the value of the field)
        let rows: Vec<(&str, &[&str], Option<&str>, Value)> = vec![
            (
                "no encoding stated, which the model defaults to JSON_NESTED",
                &["x-tenant"],
                None,
                json!({"authorization": "Bearer minted", "x-tenant": "acme"}),
            ),
            (
                "JSON_NESTED stated",
                &["x-tenant"],
                Some("JSON_NESTED"),
                json!({"authorization": "Bearer minted", "x-tenant": "acme"}),
            ),
            (
                "JSON_STRING stated",
                &["x-tenant"],
                Some("JSON_STRING"),
                json!(r#"{"authorization":"Bearer minted","x-tenant":"acme"}"#),
            ),
            (
                "a name admitted in the other case",
                &["X-Tenant"],
                None,
                json!({"authorization": "Bearer minted", "x-tenant": "acme"}),
            ),
            (
                "nothing admitted, which still carries the credential",
                &[],
                None,
                json!({"authorization": "Bearer minted"}),
            ),
            (
                "a name admitted that the request does not carry",
                &["x-absent"],
                None,
                json!({"authorization": "Bearer minted"}),
            ),
            (
                "the credential named in the list as well, which is not carried twice",
                &["Authorization", "x-tenant"],
                None,
                json!({"authorization": "Bearer minted", "x-tenant": "acme"}),
            ),
        ];
        for (case, allowed, encoding, expected) in rows {
            let mut custom = Map::new();
            propagation(allowed, encoding).set_propagated_headers(&mut custom, &carried);
            let actual = custom
                .get(PROPAGATED_HEADERS_CONTEXT_KEY)
                .cloned()
                .unwrap_or(Value::Null);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the field to carry {expected}, got {actual}"
            );
        }
    }

    /// RULE: a call with no propagated header at all states no field for them — a request
    /// carrying no credential and none of the names the target admits.
    #[test]
    fn nothing_propagated_states_no_field() {
        // (case, the names the target admits, the headers the request carries)
        let rows: Vec<(&str, &[&str], Value)> = vec![
            (
                "the target admits nothing and nothing minted a credential",
                &[],
                json!({"x-unlisted": "left behind"}),
            ),
            (
                "the request carries none of the admitted names",
                &["x-tenant"],
                json!({"x-unlisted": "left behind"}),
            ),
            ("the request carries no header at all", &[], json!({})),
        ];
        for (case, allowed, carried) in rows {
            for encoding in [None, Some("JSON_NESTED"), Some("JSON_STRING")] {
                let mut custom = Map::new();
                propagation(allowed, encoding)
                    .set_propagated_headers(&mut custom, &headers(carried.clone()));
                assert!(
                    custom.is_empty(),
                    "case {case:?} under {encoding:?}: expected no propagated-headers field, \
                     got {:?}",
                    Value::Object(custom.clone())
                );
            }
        }
    }
}
