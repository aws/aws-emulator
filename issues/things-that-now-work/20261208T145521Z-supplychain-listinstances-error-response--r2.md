Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Commit: b711942395210912eb3039bc24535ce74e9ea82b

# ListInstances judges nextToken before maxResults, inverting the refusal order its five sibling listings and the crate's own stated order use

_Filed: 2026-12-08T14:55:21Z_
_Operation: ListInstances | Class: error-response_

> _Note: this issue was identified against the code base at commit `b711942395210912eb3039bc24535ce74e9ea82b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states one refusal order for every instance-scoped call: the modelled/published member constraints first, then the store-level judgements. Its five other paginated listings implement exactly that — each calls `crate::service::validation::page_size(input.max_results)` first and only reads `nextToken` afterwards, each with a comment saying the token is deliberately read LAST so that a request breaking something else is answered about that instead of being answered as a bad token.

`ListInstances` is the one listing that does it the other way round: it decodes `nextToken` first and returns the unissued-token `ValidationException` before `page_size` is ever asked. So one request that breaks both rules is answered about different things depending on which listing it is sent to: `GET /api/instance?maxResults=0&nextToken=zz-not-hex` answers the unissued-token sentence, while `GET /api/datalake/instance/{id}/namespaces?maxResults=0&nextToken=zz-not-hex` answers the `maxResults` constraint clause. Nothing in the handler, in `validation::page_size` or in the tests states a reason for the difference — the token-decode comment in `list_instances.rs` explains only what the token is, not when it is read — and the token refusal is the one judgement the sibling comments describe as coming after everything else.

## Evidence

The inverted order, services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/ops/list_instances.rs:176-204 — the token is decoded first and `?`-propagated, and only then is the page size asked:
```
        // Where this page resumes. The token is opaque on the wire (hex), so a client
        // cannot read a store key out of it, ...
        let resume_at = match input.next_token.as_deref() {
            Some(token) => Some(decode_page_token(token, &query).ok_or_else(|| {
                ListInstancesError::from(ListInstancesErrorModeled::ValidationException(
                    ValidationException { message: Some(crate::state::UNISSUED_PAGE_TOKEN_MESSAGE.to_string()) },
                ))
            })?),
            None => None,
        };
        // How large a page this listing serves, held to the bounds the SERVICE publishes for
        // every listing's `maxResults` ...
        let page_size =
            crate::service::validation::page_size(input.max_results).map_err(|message| { ... })?;
```

The sibling order, services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/ops/list_data_lake_namespaces.rs:169-176 then :199-219 — `page_size` first, token afterwards, with the stated rule:
```
        let page_size =
            crate::service::validation::page_size(input.max_results).map_err(|message| { ... })?;
...
        // Where this page resumes, read AFTER the authorization step so an unknown instance
        // is answered as the authorization failure it is rather than as a bad token.
```
and services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/ops/list_data_lake_datasets.rs:252-256:
```
        // Where this page resumes, read AFTER the existence checks so an unknown instance or
        // namespace is answered as the refusal it is rather than as a bad token.
```
The same shape holds in list_data_integration_flows.rs:184-193 / :215-232, list_data_integration_events.rs:176-185 / :207-228 and list_data_integration_flow_executions.rs:179-188 / :249-269.

The order the crate states, services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/service/instance_authorization.rs:9-13:
```
//! 1. the request's IDENTIFIER labels and body members are held to the constraints the
//!    model declares for them, and a value outside one is `ValidationException` (HTTP 400)
//!    naming that member.
```
and the member this covers, services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/service/validation.rs:94-97:
```
/// Asked by every listing of this service, so a page size below the published minimum — one
/// whose own shape's `@range` lets through the boundary walk — is a refusal rather than a
/// page holding nothing ...
```

Test coverage: the unissued-token suite drives every listing with `nextToken` alone (tests/all/constraint_refusal_wording.rs:1201-1225 `unissued_token_forms`, :1259-1277 `assert_unissued_token_refusal`) and the published-minimum case drives `maxResults=0` alone (tests/all/instance_lifecycle.rs:627-642), so no existing test pins the combination either way.

## Steps to Reproduce

1. CreateInstance once and wait until it reports `Active`.
2. GET `/api/instance?maxResults=0&nextToken=zz-not-hex` — observe 400 ValidationException with message `nextToken is not a pagination token this service issued`.
3. GET `/api/datalake/instance/{instanceId}/namespaces?maxResults=0&nextToken=zz-not-hex` — observe 400 ValidationException with message `1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1`.
4. Repeat step 3 against `/api/data-integration/instance/{instanceId}/data-integration-flows` and `/api-data/data-integration/instance/{instanceId}/data-integration-events`: every other listing of this service answers about `maxResults`, and only `ListInstances` answers about the token.
