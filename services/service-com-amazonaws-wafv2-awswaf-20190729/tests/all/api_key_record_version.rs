// SPDX-License-Identifier: CC0-1.0

//! What an `APIKey` VALUE carries of the key's own record, end to end over the wire.
//!
//! `CreateAPIKey` answers "the generated, encrypted API key" and `GetDecryptedAPIKey`
//! "returns your API key in decrypted form" so a caller "can check the token domains
//! that you have defined for the key" — so the value is an encoding over the key's own
//! RECORD rather than a handle beside it. The sibling suite
//! [`crate::api_key_token_form`] asserts the scope, the token domains and the creation
//! instant the value carries; the RULE asserted here is the rest of that record: the
//! `Version` WAF manages the key by (`APIKeySummary$Version`, "internal value used by
//! WAF to manage the key" — `smithy_query(query="shape",shape="APIKeySummary")`) travels
//! INSIDE the value too, so the version read out of the key a client holds is the
//! version every read of that key reports, and a key whose value disagrees with the
//! record beside it is not reported as that key at all.
//!
//! Each suite asserts that over a TABLE spanning the class: both scopes, one domain to
//! the documented maximum of five, the shortest and the longest domain the model allows,
//! and the punctuation `TokenDomain`'s pattern permits — each scope kept inside
//! [`MAX_API_KEYS_PER_SCOPE`], the bound a mint is refused past.
//!
//! Every call goes through the router's front door (the `Waf` harness in
//! [`crate::web_acl_lifecycle`]); the only direct call into the crate is
//! [`decrypt_api_key`], which is how the value itself is read.

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::state::{
    decrypt_api_key, MAX_API_KEYS_PER_SCOPE, MAX_TOKEN_DOMAINS_PER_API_KEY, SCOPE_CLOUDFRONT,
    SCOPE_REGIONAL,
};

use crate::web_acl_lifecycle::Waf;

/// The longest value `TokenDomain` allows
/// (`smithy_query(query="shape",shape="TokenDomain")` → `length 1..253`, pattern
/// `^[\w\.\-/]+$`).
const MAX_TOKEN_DOMAIN_LENGTH: usize = 253;

/// One definition a key is minted over: what the row is called, the scope it lives in
/// and the token domains it names.
struct Definition {
    case: &'static str,
    scope: &'static str,
    token_domains: Vec<String>,
}

/// The table: every way a definition can differ — which scope it lives in, how many
/// token domains it names, how long they are and which punctuation they carry.
fn definitions() -> Vec<Definition> {
    let longest = format!(
        "{}.example.com",
        "d".repeat(MAX_TOKEN_DOMAIN_LENGTH - ".example.com".len())
    );
    let table = vec![
        Definition {
            case: "one domain, REGIONAL",
            scope: SCOPE_REGIONAL,
            token_domains: vec!["example.com".to_string()],
        },
        Definition {
            case: "one domain, CLOUDFRONT",
            scope: SCOPE_CLOUDFRONT,
            token_domains: vec!["example.com".to_string()],
        },
        Definition {
            case: "the shortest domain the model allows",
            scope: SCOPE_REGIONAL,
            token_domains: vec!["a".to_string()],
        },
        Definition {
            case: "the longest domain the model allows",
            scope: SCOPE_CLOUDFRONT,
            token_domains: vec![longest],
        },
        Definition {
            case: "the punctuation a domain name may carry",
            scope: SCOPE_REGIONAL,
            token_domains: vec!["a_b-c.example.com".to_string()],
        },
        Definition {
            case: "the documented maximum of five domains",
            scope: SCOPE_REGIONAL,
            token_domains: (0..MAX_TOKEN_DOMAINS_PER_API_KEY)
                .map(|index| format!("host{index}.example.com"))
                .collect(),
        },
    ];
    for scope in [SCOPE_REGIONAL, SCOPE_CLOUDFRONT] {
        let mints = table.iter().filter(|row| row.scope == scope).count();
        assert!(
            mints <= MAX_API_KEYS_PER_SCOPE,
            "the table must stay inside the {MAX_API_KEYS_PER_SCOPE} keys a scope holds, \
             got {mints} rows in {scope}"
        );
    }
    table
}

/// Mint one key for `definition`; the call must succeed and answer a key value.
async fn mint(waf: &Waf, definition: &Definition) -> String {
    let answered = waf
        .ok(
            "CreateAPIKey",
            json!({ "Scope": definition.scope, "TokenDomains": definition.token_domains }),
        )
        .await;
    answered["APIKey"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: a mint must answer an APIKey, got {answered}",
                definition.case
            )
        })
        .to_string()
}

/// The `Version` the scope's listing reports for the key `api_key`.
async fn listed_version(waf: &Waf, scope: &str, api_key: &str, case: &str) -> i64 {
    let page: Value = waf.ok("ListAPIKeys", json!({ "Scope": scope })).await;
    let summary = page["APIKeySummaries"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: a listing must carry summaries, got {page}"))
        .iter()
        .find(|summary| summary["APIKey"].as_str() == Some(api_key))
        .unwrap_or_else(|| panic!("case {case:?}: the listing must carry the minted key, got {page}"))
        .clone();
    summary["Version"]
        .as_i64()
        .unwrap_or_else(|| panic!("case {case:?}: a summary must carry a Version, got {summary}"))
}

/// RULE: the version WAF manages a key by travels inside the key VALUE, so the version
/// read out of the value a client holds is the version the key's own reads report —
/// whatever definition the key was minted over.
#[tokio::test]
async fn a_minted_key_carries_the_version_its_reads_report() {
    let waf = Waf::new();
    for definition in definitions() {
        let case = definition.case;
        let api_key = mint(&waf, &definition).await;
        let carried = decrypt_api_key(&api_key).unwrap_or_else(|| {
            panic!("case {case:?}: the key value itself must decrypt, got {api_key:?}")
        });
        let reported = listed_version(&waf, definition.scope, &api_key, case).await;
        assert_eq!(
            i64::from(carried.version),
            reported,
            "case {case:?}: the value must carry the version the key's reads report \
             ({reported}), got {carried:?}"
        );
        // A version WAF manages the key by is its own bookkeeping, so it is a number the
        // model allows (`APIKeyVersion`, `range(min 0)`) and not a caller's value.
        assert!(
            carried.version >= 0,
            "case {case:?}: the version must satisfy APIKeyVersion's own range, got \
             {carried:?}"
        );

        // Nothing re-versions a stored key, so reading it again reports the same version
        // the value carries, and a read of the value itself still agrees with it.
        let again = listed_version(&waf, definition.scope, &api_key, case).await;
        let carried_again = decrypt_api_key(&api_key).unwrap_or_else(|| {
            panic!("case {case:?}: the key value must keep decrypting, got {api_key:?}")
        });
        assert_eq!(
            (again, i64::from(carried_again.version)),
            (reported, i64::from(carried.version)),
            "case {case:?}: a read must leave the key's version alone, got {again} beside \
             {carried_again:?}"
        );
    }
}

/// RULE: a key whose value does not carry the record this scope holds for it is not
/// reported as that key — the decrypted read is answered from the VALUE, so a key of
/// another definition, of the other scope, or one no mint of this service answered, is
/// not read back as the key the request named.
#[tokio::test]
async fn a_key_is_only_read_back_through_the_record_its_own_value_carries() {
    let waf = Waf::new();
    let mut minted: Vec<(&'static str, &'static str, String, Vec<String>)> = Vec::new();
    for definition in definitions() {
        let api_key = mint(&waf, &definition).await;
        let mut expected = definition.token_domains.clone();
        expected.sort();
        expected.dedup();
        minted.push((definition.case, definition.scope, api_key, expected));
    }

    for (case, scope, api_key, expected) in &minted {
        // The value's own record is what the decrypted read reports: the domains it was
        // minted over, as the set they are.
        let decrypted = waf
            .ok(
                "GetDecryptedAPIKey",
                json!({ "Scope": scope, "APIKey": api_key }),
            )
            .await;
        let reported: Vec<String> = decrypted["TokenDomains"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected TokenDomains, got {decrypted}"))
            .iter()
            .map(|domain| domain.as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            &reported, expected,
            "case {case:?}: the read must report the record the value carries, got \
             {reported:?}"
        );

        // A key minted in the OTHER scope is a key of another namespace: the scope asked
        // holds no such key, whatever the value decrypts to.
        let other = if *scope == SCOPE_REGIONAL {
            SCOPE_CLOUDFRONT
        } else {
            SCOPE_REGIONAL
        };
        if minted
            .iter()
            .any(|(_, held, value, _)| held == &other && value == api_key)
        {
            continue;
        }
        let refused = waf
            .refused(
                "GetDecryptedAPIKey",
                json!({ "Scope": other, "APIKey": api_key }),
                "WAFNonexistentItemException",
                case,
            )
            .await;
        assert!(
            refused["TokenDomains"].is_null(),
            "case {case:?}: a key the scope does not hold must report no record, got \
             {refused}"
        );
    }
}
