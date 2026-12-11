Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: e0ff0b13bc28e8e8b72437bbfbf9ae648575a695

# State the unissued-NextToken refusal rule once, as the crate states its other cross-handler rules

_Filed: 2026-12-11T12:58:26Z_
_Operation: ListAppInstances | Class: maintainability_

> _Note: this issue was identified against the code base at commit `e0ff0b13bc28e8e8b72437bbfbf9ae648575a695`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate deliberately states every rule that several handlers must answer identically in ONE place, and has each handler only wrap the verdict in the variant of its own generated error enum — that is the whole argument of `src/state/unresolved_arn.rs` and `src/state/tagging_arn.rs`. The page-token rule is the one cross-handler rule that escaped that treatment: the decision "a `NextToken` this listing did not issue is the modelled `BadRequestException`, carrying `Code` `BadRequest` and the sentence `NextToken is not a token this listing issued`" is restated INLINE in all five paginated handlers, and the listing SCOPE a token is minted and verified under (`format!("{}:{}", Self::NAME, <arn>)`) is likewise recomputed in four of them.

These are five copies of one rule, not five different rules, so they can drift: a copy that worded the sentence differently, carried another `Code`, or built the scope differently (a different separator, or the operation name omitted) would make one listing answer an unissued token differently from the other four, or would let a token minted by one listing resume another over the same store key — exactly the drift the crate's two existing rule modules were written to prevent.

The fix is the shape the crate already uses twice: a single `crate::state` function that answers the refusal's `code` and `message` (the way `unresolved_arn_refusal` answers a class plus `code`/`message`), plus one function that builds a listing's scope from the operation name and the ARN it is scoped by. Each handler keeps its own `ok_or_else` wrapping into its own error enum, so every response body, every status, every issued token and every existing test stays byte-for-byte identical.

## Evidence

The crate's own stated convention for a rule several handlers must answer identically —

services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state/unresolved_arn.rs:8-13:
```
//! one: this store holds no resource under that ARN, so which error class and which
//! sentence does the refusal carry. What those handlers cannot share is the error ENUM —
//! each operation's generated enum is its own type — so the decision is stated here once and
//! each handler only wraps it in the variant of its own enum. A change to the rule is then
//! made in one place and the answers of the many operations that make this distinction
//! cannot drift apart.
```

services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state/tagging_arn.rs:8-11:
```
//! only wraps it in the variant of its own enum. A change to the rule is then made in one
//! place and the three answers cannot drift apart.
```

The page-token refusal rule, restated inline instead — five copies of the same branch, code and sentence:

services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/list_app_instances.rs:154-170:
```
        // `NextToken` is opaque, authenticated under this store's own key and scoped to
        // the listing that issued it, so one this listing never issued is a bad request
        // rather than an empty page or a page position nobody was offered.
        let token_key = state.page_token_key();
        let after = match input.next_token.as_deref() {
            Some(token) => Some(
                crate::state::decode_page_token(&token_key, Self::NAME, token).ok_or_else(|| {
                    ListAppInstancesErrorModeled::BadRequestException(BadRequestException {
                        code: Some("BadRequest".to_string()),
                        message: Some(
                            "NextToken is not a token this listing issued".to_string(),
                        ),
                    })
                })?,
            ),
            None => None,
        };
```

services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/list_app_instance_users.rs:191-204:
```
        let scope = format!("{}:{}", Self::NAME, instance.arn);
        let after = match input.next_token.as_deref() {
            Some(token) => Some(
                crate::state::decode_page_token(&token_key, &scope, token).ok_or_else(|| {
                    ListAppInstanceUsersErrorModeled::BadRequestException(BadRequestException {
                        code: Some("BadRequest".to_string()),
                        message: Some(
                            "NextToken is not a token this listing issued".to_string(),
                        ),
                    })
                })?,
            ),
            None => None,
        };
```

services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/list_app_instance_bots.rs:192-203 — same branch, same `"BadRequest"`, same sentence, `let scope = format!("{}:{}", Self::NAME, instance.arn);`
services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/list_app_instance_admins.rs:217-230 — same, `let scope = format!("{}:{}", Self::NAME, input.app_instance_arn);`
services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/list_app_instance_user_endpoints.rs:195-210 — same, `let scope = format!("{}:{}", Self::NAME, user.arn);`

`grep -n 'NextToken is not a token this listing issued|let scope = format!|decode_page_token' src/ops` returns exactly those five handlers and no shared helper; `src/state.rs:68-77` re-exports the tagging and unresolved-ARN rule helpers but nothing for the page-token refusal, and `src/state.rs` itself exposes only `encode_page_token`, `decode_page_token`, `paginate` and `page_token_key` (state.rs:1363, 1386, 1419, 394).

Existing tests that cover the behaviour and must stay unchanged:
- tests/all/app_instance_lifecycle.rs:814 `a_listing_refuses_a_page_request_it_cannot_honour`
- tests/all/app_instance_lifecycle.rs:1615 `only_a_token_a_listing_itself_issued_resumes_it`
- tests/all/app_instance_lifecycle.rs:1833 `a_respelling_of_an_issued_token_resumes_no_page`
- tests/all/app_instance_lifecycle.rs:719 `a_paginated_listing_partitions_the_whole_collection`
- tests/all/app_instance_bots.rs:510 `a_listing_refuses_what_it_cannot_honour`, :434 `pagination_partitions_the_whole_collection`
- tests/all/app_instance_admin_listing.rs:386 `an_admin_listing_refuses_what_it_cannot_honour`, :301 `pagination_partitions_the_whole_admin_list`, :640 `an_issued_page_token_is_one_width_whatever_request_text_it_was_minted_under`
- tests/all/user_endpoint_registration.rs:1097 `a_listing_pages_over_the_endpoints_one_user_holds`

## Steps to Reproduce

1. Open the five paginated handlers in services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/: list_app_instances.rs, list_app_instance_users.rs, list_app_instance_bots.rs, list_app_instance_admins.rs, list_app_instance_user_endpoints.rs.
2. Compare the `NextToken` block in each (list_app_instances.rs:154-170, list_app_instance_users.rs:191-204, list_app_instance_bots.rs:192-203, list_app_instance_admins.rs:217-230, list_app_instance_user_endpoints.rs:195-210): all five carry the same branch, the same `Code` literal `"BadRequest"` and the same sentence `NextToken is not a token this listing issued`, and four of them rebuild the listing scope with the same `format!("{}:{}", Self::NAME, <arn>)`.
3. Grep `src/state.rs` and `src/state/` for a shared page-token refusal helper: there is none, while the crate DOES centralise its unresolved-ARN rule (src/state/unresolved_arn.rs:234 `unresolved_arn_refusal`) and its tagging-ARN rule (src/state/tagging_arn.rs:343 `tagging_arn_refusal`) for exactly the same reason, stated at unresolved_arn.rs:8-13 and tagging_arn.rs:8-11.
4. Confirm the drift the copies allow: change the sentence or the `Code` in ONE of the five handlers, or change that handler's scope separator, and the crate still compiles while that listing now answers an unissued token differently from the other four (or mints tokens another listing could resume).
