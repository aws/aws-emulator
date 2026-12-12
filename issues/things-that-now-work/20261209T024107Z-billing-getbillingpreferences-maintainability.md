Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 48cf49ede4c0e4ed2b2ec3ebcf5b301301f75a50

# The page-token mint/accept rule is implemented a second time inside GetBillingPreferences, against state.rs's own "one page-token codec and one acceptance rule"

_Filed: 2026-12-09T02:41:07Z_
_Operation: GetBillingPreferences | Class: maintainability_

> _Note: this issue was identified against the code base at commit `48cf49ede4c0e4ed2b2ec3ebcf5b301301f75a50`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every paginated read of this crate but one goes through the shared pair in `crate::state`: `encode_scoped_page_token` (scope fields joined by `PAGE_TOKEN_FIELD_SEPARATOR`, then `encode_page_token`, which binds the cursor to the minting read and authenticates it under the store key) and `decode_scoped_page_token` (decode, compare each named scope field by position, classify as `Cursor` / `OtherSequence(names)` / `Unusable`). `GetBillingPreferences` instead carries its OWN `encode_page_token` and `decode_page_token` beside its handler, which re-implement the same four decisions — bind to the minting read (here: the feature), bind to the selected sequence (here: the filter scope digest), authenticate under the store key, and refuse anything else as the `cannotParse` ValidationException.

The two copies are the same rule, so they can drift: the shared decoder reads its scope fields POSITIONALLY with `splitn(scope.len() + 1, PAGE_TOKEN_FIELD_SEPARATOR)`, while the local one reads exactly two fields with two `split_once(':')`. A change to the shared separator, to the `Unusable` classification, or to the `OtherSequence` refusal wording reaches ten reads and not this one. The shared helper can already express both of this read's named scope fields — its `OtherSequence(names)` renders exactly the sentence this handler hand-rolls — so the duplication buys only the base64 transcoding the local doc justifies on PageToken length grounds; that transcoding is one of the four decisions, not the rule itself.

Folding this read onto the shared mint/accept pair (with the transcoding chosen per read) leaves every response byte and every assertion unchanged: the tokens stay base64, the resume behaviour stays the same, and the two refusal sentences are the ones the shared `OtherSequence` path already produces for scope members named "feature" and "set of filters".

## Evidence

The crate states the rule it then breaks, in `services/service-com-amazonaws-billing-awsbilling/src/state.rs:2610-2612` (doc of `encode_scoped_page_token`):

    /// The transcoding, the binding to the read that minted the token and the
    /// authentication under the store's key are [`encode_page_token`]'s, so this
    /// crate keeps one page-token codec and one acceptance rule.

Copy 1 — the shared acceptance rule, `state.rs:2660-2686`:

    pub fn decode_scoped_page_token<'scope>(
        key: &PageTokenKey, read_by: &str, token: &str, scope: &'scope [(&str, &str)],
    ) -> ScopedPageToken<'scope> {
        let Some(payload) = decode_page_token(key, read_by, token) else {
            return ScopedPageToken::Unusable;
        };
        let mut fields = payload.splitn(scope.len() + 1, PAGE_TOKEN_FIELD_SEPARATOR);
        for (names, value) in scope {
            let Some(stored) = fields.next() else { return ScopedPageToken::Unusable; };
            if stored != *value { return ScopedPageToken::OtherSequence(names); }
        }
        ...

and the refusal every sharing read renders it with, `src/ops/list_billing_views.rs:385-388`:

    crate::state::ScopedPageToken::OtherSequence(names) => Err(invalid_field(
        "nextToken",
        &format!("the pagination token was issued for another {names}"),
    )),

Copy 2 — the same rule again, `src/ops/get_billing_preferences.rs:220-229` and `:237-281`:

    fn encode_page_token(key: &crate::state::PageTokenKey, feature: &str, scope: &str, cursor: &str) -> String {
        ::aws_smithy_types::base64::encode(key.mint(&format!(
            "{feature}{PAGE_TOKEN_SEPARATOR}{scope}{PAGE_TOKEN_SEPARATOR}{cursor}"
        )))
    }

    fn decode_page_token(...) -> Result<String, GetBillingPreferencesError> {
        let decoded = ::aws_smithy_types::base64::decode(token).ok()
            .and_then(|bytes| key.cursor_of(&bytes))
            .and_then(|text| {
                let (stored_feature, rest) = text.split_once(PAGE_TOKEN_SEPARATOR)?;
                let (stored_scope, cursor) = rest.split_once(PAGE_TOKEN_SEPARATOR)?;
                ...
        if stored_feature != feature {
            return Err(invalid_field("nextToken", "the pagination token was issued for another feature"));
        }
        if stored_scope != scope {
            return Err(invalid_field("nextToken", "the pagination token was issued for another set of filters"));
        }

The crate's own tests record the duplication rather than the sharing — `tests/all/token_scope.rs:592-596`:

    /// `GetBillingPreferences` spells its own tokens in base64 rather than hex — a
    /// `PreferenceKey` is long enough that hex would not fit the modeled `PageToken`
    /// once the authenticator travels with it — so it is not a row of the table
    /// above. The rule is the same one, ...

and `tests/all/page_token_codec.rs:88-90`:

    /// ... For the read whose tokens are not hex (`GetBillingPreferences` spells its own in
    /// base64), so the caller of this chooses the spelling.

while the same suite's own header claims one codec, `tests/all/page_token_codec.rs:3`: "The crate's ONE page-token codec, driven through the paginated reads that share it."

Test coverage that must stay green and unchanged: `tests/all/billing_preference_pagination.rs` (how GetBillingPreferences pages), `tests/all/token_scope.rs` (the shared table plus `the_preference_read_refuses_a_cut_point_of_its_own_walk_a_caller_assembled`), `tests/all/page_token_codec.rs` (the shared encoder's form and its accept/refuse spellings), `tests/all/paginated_page_size.rs` and `tests/all/benefit_level_sharing_filter.rs` (which resumes a filtered preference walk).

## Steps to Reproduce

1. Read `services/service-com-amazonaws-billing-awsbilling/src/state.rs:2562-2686` — `encode_page_token`, `encode_scoped_page_token`, `decode_page_token`, `decode_scoped_page_token` — and note the doc at :2610-2612 asserting the crate keeps one page-token codec and one acceptance rule.
2. Grep the crate for the shared pair: `rg 'scoped_page_token' services/service-com-amazonaws-billing-awsbilling/src/ops` — ten paginated reads (ListBillingViews, ListBillingViewSegments, ListSourceViewsForBillingView, ListContracts, ListContractual*, ListBusinessSupport*, ListEnterpriseSupportLinkedAccountCharges, GetCreditAllocationHistory) mint and accept through it.
3. Read `src/ops/get_billing_preferences.rs:180-281` and see the eleventh read carrying its own `PAGE_TOKEN_SEPARATOR`, `encode_page_token` and `decode_page_token`, which repeat the bind-to-read / bind-to-scope / authenticate / refuse decisions the shared pair already takes.
4. Compare the two scope readings: `splitn(scope.len() + 1, PAGE_TOKEN_FIELD_SEPARATOR)` in `state.rs:2671` against two `split_once(PAGE_TOKEN_SEPARATOR)` in `get_billing_preferences.rs:247-248` — a change to one does not reach the other.
5. Compare the refusal sentences: `list_billing_views.rs:387` builds "the pagination token was issued for another {names}" from the shared `OtherSequence(names)`, while `get_billing_preferences.rs:271` and `:277` spell the same two sentences by hand.
