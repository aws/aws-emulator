// SPDX-License-Identifier: CC0-1.0

//! The documentation a `ProductRestEndpointPage`'s display content is GENERATED from: the one
//! REST endpoint the page's identifier names, as the service that OWNS REST APIs documents
//! it.
//!
//! "By default, this is the documentation of your REST API from API Gateway"
//! (`DisplayContentOverrides$Body`), and "The operation name of the product REST endpoint"
//! (`DisplayContentOverrides$OperationName`) — so the two members a page reports beside its
//! invoke URL are not values this service invents: they are READ out of the REST API the
//! identifier names, under the stage it names, for the method and path it names. A page whose
//! endpoint the REST control plane documents therefore carries that documentation, and the
//! members are reported only where there is something there to report
//! ([`GeneratedEndpointDocumentation`]).
//!
//! Whether the generation can be made AT ALL is the narrower question
//! [`generate_rest_endpoint_documentation`] answers first: the documentation a page is
//! generated from lives only in the store that owns REST APIs, so a generation whose
//! `RestApiId`/`Stage` pair names nothing there has no documentation to read and settles the
//! page on its terminal failure status instead of producing a page — which is what the
//! modelled `Status`/`StatusException` pair reports
//! ([`super::ProductRestEndpointPage::reported_status`]). That is NARROWER than the question a
//! WRITE is admitted on ([`super::unresolved_rest_endpoint`], which resolves the pair against
//! every store the account's APIs live in, because the account has ONE api-id space): an id
//! that names an HTTP or WebSocket API of this service names an api the account really has,
//! and no REST API documentation to generate a page from.
//!
//! The other service's store is reached through its own `state` accessor on the SHARED engine,
//! and under the same lock order as every cross-store question of this crate: the store is
//! locked and released BEFORE this service's own store lock is taken by the caller.
//!
//! Nothing is cached and nothing is generated per READ: a write generates the page's content
//! and stores it, so an API documented, deployed or deleted afterwards does not rewrite a page
//! that already settled, and a read of the page asks nothing of anybody.

use super::*;

use ::service_com_amazonaws_apigateway_backplanecontrolservice::state as rest;

/// What the generation of one page's display content produced out of the REST endpoint the
/// page documents: the endpoint's operation name and the API documentation rendered for it.
///
/// Both members are the DEFAULTS a page reports where the request overrode neither
/// ([`super::resolve_endpoint_display_content`]), and both are `None` where the REST endpoint
/// the identifier names carries nothing to report — an API whose resource tree holds no such
/// method, or a method nothing has documented. A member with nothing behind it is reported by
/// nobody, rather than filled with a value invented here.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GeneratedEndpointDocumentation {
    /// "The operation name of the product REST endpoint": the method and the resource path
    /// the documented endpoint IS, in the form [`operation_name`] renders.
    pub operation_name: Option<String>,
    /// "The API documentation" (`EndpointDisplayContentResponse$Body`) of that endpoint, as
    /// [`rendered_body`] renders it out of the API's documentation parts and the method's
    /// modelled responses.
    pub body: Option<String>,
}

/// The documentation the display content of a page over the REST endpoint `parts` identify is
/// generated from, or `Err(the StatusException to report)` for a generation that has no REST
/// endpoint to read at all.
///
/// The generation reads the API the identifier names out of the service that OWNS REST APIs
/// and their documentation (the API Gateway v1 control plane), under the stage it names: an
/// id or a stage name that store holds no record for leaves nothing to generate, so the page
/// settles [`super::STATUS_FAILED`] carrying the exception the page's own failure is reported
/// with ([`super::rest_endpoint`]). An
/// endpoint that store DOES hold is generated from the method the identifier's `Method` and
/// `Path` select there ([`documentation_of`]).
///
/// A HOP THAT CANNOT BE MADE IS EVIDENCE OF NOTHING, exactly as in
/// [`super::unresolved_rest_endpoint`]: an engine carrying no API Gateway (v1) store cannot be
/// asked what documentation the account's REST APIs have, so no failure is claimed there and
/// no documentation is invented either.
///
/// Call it BEFORE this service's own store lock is taken — see this module's documentation.
pub fn generate_rest_endpoint_documentation<
    Eng: ::std::marker::Send + ::std::marker::Sync + 'static,
>(
    engine: &Eng,
    parts: &wire::IdentifierParts,
) -> Result<GeneratedEndpointDocumentation, wire::StatusException> {
    let Some(owner) = rest::service_state(engine) else {
        return Ok(GeneratedEndpointDocumentation::default());
    };
    let rest_apis = owner.lock();
    let Some(rest_api) = rest_apis.rest_apis.get(&parts.rest_api_id) else {
        return Err(super::rest_endpoint::generation_failure(parts));
    };
    // The documentation generated is of the ENDPOINT OF ONE STAGE, so a REST API the account
    // has under a name it has no such stage for leaves nothing to generate either. The write
    // is admitted while ANY store holds the pair, so this is reached where the account holds an
    // api of that id in BOTH control planes and only the OTHER one carries the stage — the two
    // stores mint ids from sequences of their own, so one id can name a record in each.
    if !rest_api.stages.contains_key(&parts.stage) {
        return Err(super::rest_endpoint::generation_failure(parts));
    }
    Ok(documentation_of(rest_api, parts))
}

/// The documentation `rest_api` carries for the endpoint `parts` select of it: the method the
/// identifier's `Method` names on the resource its `Path` names.
///
/// The identifier's `Path` is the resource's own path, which the REST control plane
/// materialises on every resource of the tree (`Resource$path`), and its `Method` is the
/// method's HTTP verb, which that store keys a resource's methods by. An endpoint the API's
/// tree does not hold carries no documentation, which is reported as the absence of both
/// members rather than as a failure of the page: the identifier named an API and a stage the
/// account HAS, so there is a page — it is its content that has nothing in it.
fn documentation_of(
    rest_api: &rest::RestApiEntry,
    parts: &wire::IdentifierParts,
) -> GeneratedEndpointDocumentation {
    let Some(resource) = rest_api
        .resources
        .values()
        .find(|resource| same_resource_path(&resource.path, &parts.path))
    else {
        return GeneratedEndpointDocumentation::default();
    };
    // A resource's methods are keyed by uppercase HTTP verb in the store that owns them, which
    // is the spelling API Gateway holds a method under whatever case a caller wrote.
    let Some(method) = resource.methods.get(&parts.method.to_ascii_uppercase()) else {
        return GeneratedEndpointDocumentation::default();
    };
    GeneratedEndpointDocumentation {
        operation_name: operation_name(&method.http_method, &resource.path),
        body: rendered_body(rest_api, resource, method),
    }
}

/// Whether the resource path a REST API materialised and the one a page's identifier names
/// are the same path.
///
/// One path, two spellings: a trailing separator names the same resource as none, and the
/// root resource's own path IS the separator. Everything else is compared as written, because
/// a resource path is case-sensitive.
fn same_resource_path(stored: &str, named: &str) -> bool {
    normalized_resource_path(stored) == normalized_resource_path(named)
}

/// `path` without a trailing separator, and the separator itself for the root resource.
fn normalized_resource_path(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        RESOURCE_PATH_SEPARATOR
    } else {
        trimmed
    }
}

/// The separator a REST API's resource paths are built from, and the whole path of the root
/// resource.
const RESOURCE_PATH_SEPARATOR: &str = "/";

/// The `OperationName` a page reports for the endpoint it documents: the method's HTTP verb
/// and the resource path it is put on, which together ARE the endpoint — the form a portal
/// names one REST endpoint by, as the recorded pages of a documented stage carry it
/// (`GET - /pets` for the `GET` method of `/pets`).
///
/// `None` for an endpoint whose rendering does not fit the member
/// (`DisplayContentOverrides$OperationName` is len 1..255, while an `IdentifierParts$Path`
/// alone is len 1..4096): a name clipped in the middle names a different endpoint, so the
/// member is left to the caller's own override rather than reported wrong.
fn operation_name(http_method: &str, resource_path: &str) -> Option<String> {
    let rendered = format!("{http_method}{OPERATION_NAME_SEPARATOR}{resource_path}");
    (rendered.chars().count() <= MAX_OPERATION_NAME_LENGTH).then_some(rendered)
}

/// What stands between the method and the path of an [`operation_name`].
const OPERATION_NAME_SEPARATOR: &str = " - ";

/// The most characters `DisplayContentOverrides$OperationName` admits
/// (`__stringMin1Max255`, from `smithy_query(query="shape",
/// shape="DisplayContentOverrides")`).
const MAX_OPERATION_NAME_LENGTH: usize = 255;

/// The API documentation a page's `Body` carries for one endpoint: the documentation the API
/// holds for that method, and the responses the method models, as markdown.
///
/// The documentation of a REST API lives in its `DocumentationPart` records, each pinned to
/// one entity of the API by its `location` — so the body of ONE endpoint is rendered from the
/// parts that locate at that endpoint: the `METHOD` part describing the method itself, then a
/// `### Responses` section with one `#### <statusCode>` heading per response the method
/// models, each followed by the `RESPONSE` part describing it. That is the shape a recorded
/// page of a documented method carries, and the sections it has are exactly the ones the API
/// documents: a method nothing documents and nothing responds renders no body at all, and the
/// member is then reported by nobody.
///
/// The rendering is clamped to what the member admits (`EndpointDisplayContentResponse$Body`
/// is len 1..32768): documentation is written by the caller, in records bounded far wider
/// than this one member.
fn rendered_body(
    rest_api: &rest::RestApiEntry,
    resource: &rest::ResourceEntry,
    method: &rest::MethodEntry,
) -> Option<String> {
    let mut blocks: Vec<String> = Vec::new();
    if let Some(described) = documented_text(
        rest_api,
        METHOD_DOCUMENTATION_TYPE,
        &resource.path,
        &method.http_method,
        ::std::option::Option::None,
    ) {
        blocks.push(described);
    }
    if !method.method_responses.is_empty() {
        blocks.push(RESPONSES_HEADING.to_string());
        for status_code in method.method_responses.keys() {
            blocks.push(format!("{RESPONSE_STATUS_HEADING_PREFIX}{status_code}"));
            if let Some(described) = documented_text(
                rest_api,
                RESPONSE_DOCUMENTATION_TYPE,
                &resource.path,
                &method.http_method,
                Some(status_code),
            ) {
                blocks.push(described);
            }
        }
    }
    if blocks.is_empty() {
        return ::std::option::Option::None;
    }
    let rendered = format!(
        "{}{BLOCK_SEPARATOR}",
        blocks.join(BLOCK_SEPARATOR).trim_end_matches(BLOCK_SEPARATOR)
    );
    Some(clamped(rendered, MAX_BODY_LENGTH))
}

/// What separates two blocks of rendered markdown — the blank line a heading and a paragraph
/// are read as separate blocks across.
const BLOCK_SEPARATOR: &str = "\n\n";

/// The heading the responses of the documented method are rendered under.
const RESPONSES_HEADING: &str = "### Responses";

/// What each response of the documented method is rendered under, before its status code.
const RESPONSE_STATUS_HEADING_PREFIX: &str = "#### ";

/// The `DocumentationPart` entity type whose parts describe a METHOD of a REST API, from
/// `DocumentationPartType`'s own catalog in the service that owns documentation parts.
const METHOD_DOCUMENTATION_TYPE: &str = "METHOD";

/// The `DocumentationPart` entity type whose parts describe one RESPONSE of a method.
const RESPONSE_DOCUMENTATION_TYPE: &str = "RESPONSE";

/// The most characters `EndpointDisplayContentResponse$Body` admits
/// (`__stringMin1Max32768`, from `smithy_query(query="shape",
/// shape="EndpointDisplayContentResponse")`).
const MAX_BODY_LENGTH: usize = 32768;

/// `text` within `most` characters: what a member bounded at `most` can carry of it.
fn clamped(text: String, most: usize) -> String {
    if text.chars().count() <= most {
        return text;
    }
    text.chars().take(most).collect()
}

/// The prose the API documents one entity with: the content of the `DocumentationPart` of
/// `entity_type` that locates at `resource_path`/`http_method` (and `status_code`, for an
/// entity that has one), or `None` where the API documents that entity with nothing.
///
/// A part's location may be written for ONE entity or for a whole class of them: "The HTTP
/// verb of a method. The default value is `*` for any method" (`DocumentationPartLocation`'s
/// own documentation), and a status code reads the same way — so a part written for the one
/// method is preferred, and a part written for any of them applies where there is no such
/// part. A location's `path` defaults to the root resource, which is the path a part carrying
/// none documents.
fn documented_text(
    rest_api: &rest::RestApiEntry,
    entity_type: &str,
    resource_path: &str,
    http_method: &str,
    status_code: Option<&String>,
) -> Option<String> {
    let mut wildcarded: Option<String> = ::std::option::Option::None;
    for part in rest_api.documentation_parts_in_creation_order() {
        if !part.location.r#type.eq_ignore_ascii_case(entity_type) {
            continue;
        }
        let located_path = part
            .location
            .path
            .as_deref()
            .unwrap_or(RESOURCE_PATH_SEPARATOR);
        if !same_resource_path(located_path, resource_path) {
            continue;
        }
        let located_method = part.location.method.as_deref().unwrap_or(ANY_ENTITY);
        let located_status = part.location.status_code.as_deref().unwrap_or(ANY_ENTITY);
        let method_matches = located_method.eq_ignore_ascii_case(http_method);
        let status_matches = status_code.is_none_or(|code| located_status == code.as_str());
        if (method_matches || located_method == ANY_ENTITY)
            && (status_matches || located_status == ANY_ENTITY)
        {
            let Some(described) = described_by(&part.properties) else {
                continue;
            };
            // The part written for this very entity is the one it is documented by; one
            // written for any entity of its class documents it only where that one is absent.
            if method_matches && status_matches {
                return Some(described);
            }
            wildcarded = wildcarded.or(Some(described));
        }
    }
    wildcarded
}

/// What a documentation part's location names when it is written for any entity of its class
/// rather than for one.
const ANY_ENTITY: &str = "*";

/// The prose one `DocumentationPart` describes its entity with, out of the content map it
/// carries: "The map must be encoded as a JSON string"
/// (`DocumentationPart$properties`), and what a portal renders of it is the entity's
/// DESCRIPTION, or its summary for a part that carries only one.
///
/// A part whose content map is not a JSON object, or carries neither, describes the entity
/// with nothing: there is no prose to render, which is reported as the absence of the block
/// rather than as the text of the map.
fn described_by(properties: &str) -> Option<String> {
    let content: ::serde_json::Value = ::serde_json::from_str(properties).ok()?;
    [DESCRIPTION_PROPERTY, SUMMARY_PROPERTY]
        .into_iter()
        .filter_map(|key| content.get(key).and_then(::serde_json::Value::as_str))
        .find(|described| !described.trim().is_empty())
        .map(::std::string::ToString::to_string)
}

/// The content-map key carrying the described entity's own description.
const DESCRIPTION_PROPERTY: &str = "description";

/// The content-map key carrying its one-line summary, which is what a part that describes the
/// entity with no description describes it with.
const SUMMARY_PROPERTY: &str = "summary";

