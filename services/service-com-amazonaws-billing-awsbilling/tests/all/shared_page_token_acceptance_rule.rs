// SPDX-License-Identifier: CC0-1.0

//! The crate's ONE page-token acceptance rule, driven through a read from each
//! of the two places that used to decide it: `GetBillingPreferences`, which
//! carried a codec of its own, and `ListBillingViews`, which has always gone
//! through `state::encode_scoped_page_token` / `state::decode_scoped_page_token`.
//!
//! Every response byte either read answers with is unchanged by the fold onto
//! that shared pair. What this suite pins is that one rule now decides every
//! `nextToken` both reads issue and take back: a token is bound to the READ
//! that minted it, bound to the SEQUENCE the minting request selected,
//! authenticated under the store's secret, and refused otherwise — so a read
//! handed a cut point of another sequence names the differing scope member in
//! one sentence, and a read handed a token another read minted answers the one
//! unreadable-token refusal.
//!
//! The rows differ along what the rule generalises over: which read answers,
//! which scope member differs between the minting and the replaying request
//! (the feature paged, the filters that narrow it, the ARNs selected, the view
//! types selected), and which direction it differs in (a filter added, and a
//! filter dropped). The SPELLING of the token bytes is the one thing a read
//! still chooses — base64 for the preference walk, whose cursor is a modeled
//! `PreferenceKey`, hex for the view walk — so the first test reads the shared
//! payload back out of a base64 token to show it is the shared pair's.

use serde_json::{json, Value};
use service_common::page_tokens::AUTHENTICATOR_BYTES;
use smithy_server_runtime::MultiServiceRouter;

// The awsJson1_0 harness — a router over ONE shared engine, plus `call` and
// `error_code` — already exists for the billing-view lifecycle suite, so this
// module reuses it instead of building a second one.
use crate::billing_views::{
    call, emulator_with_engine, error_code, plant_source_views, ACCOUNT_ID, PRIMARY_ARN,
};

/// The `message` either read refuses a token it cannot read back at all with.
const PAGE_TOKEN_REFUSAL: &str = "nextToken is not a token this service issued";

/// The `fieldList` entry that refusal names `nextToken` with.
const PAGE_TOKEN_FIELD_REFUSAL: &str = "The pagination token is not valid.";

/// The `ValidationExceptionReason` for input the service cannot read back.
const CANNOT_PARSE: &str = "cannotParse";

/// The `ValidationExceptionReason` for a member whose value the service read
/// back and then refused — a token of another sequence.
const FIELD_VALIDATION_FAILED: &str = "fieldValidationFailed";

/// Two further billing views of the caller's account, one sorting below the
/// account's own `PRIMARY` view and one above it, so the view walk has three
/// entries and a page of one leaves two behind.
const LOWER_CUSTOM_ARN: &str = "arn:aws:billing::000000000000:billingview/alpha-shared-rule";
const UPPER_CUSTOM_ARN: &str = "arn:aws:billing::000000000000:billingview/zeta-shared-rule";

/// The preference keys both features below hold, in the order the walk reports
/// them.
const PREFERENCE_KEYS: [&str; 2] = ["shared/rule/a", "shared/rule/b"];

/// The world both reads page over: two preference keys under each of two
/// features, and two further billing views beside the account's `PRIMARY` one.
async fn world() -> MultiServiceRouter {
    let (router, engine) = emulator_with_engine();
    plant_source_views(
        &engine,
        &[LOWER_CUSTOM_ARN.to_string(), UPPER_CUSTOM_ARN.to_string()],
    );
    for feature in ["RI_SHARING", "CREDIT_SHARING"] {
        let keys: Vec<Value> = PREFERENCE_KEYS
            .iter()
            .map(|key| json!({ "key": key, "value": "ENABLED" }))
            .collect();
        let (status, written) = call(
            &router,
            "UpdateBillingPreferences",
            &json!({ "feature": feature, "billingPreferencesPerKey": keys }),
        )
        .await;
        assert_eq!(
            status, 200,
            "setup: expected the preferences of {feature:?} to be written, got {status} {written:?}"
        );
    }
    router
}

/// What a page of `operation` reported, whichever read answered: the preference
/// keys, or the billing-view ARNs.
fn entries(operation: &str, body: &Value) -> Vec<String> {
    let (list, member) = match operation {
        "GetBillingPreferences" => ("billingPreferences", "key"),
        _ => ("billingViews", "arn"),
    };
    body.get(list)
        .and_then(Value::as_array)
        .map(|listed| {
            listed
                .iter()
                .map(|entry| {
                    entry
                        .get(member)
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The `nextToken` a first page of ONE entry of `request` hands back.
async fn issued_token(
    router: &MultiServiceRouter,
    operation: &str,
    request: &Value,
    case: &str,
) -> String {
    let mut first = request.clone();
    first["maxResults"] = json!(1);
    let (status, page) = call(router, operation, &first).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 for a first page of one entry, got {status} {page:?}"
    );
    page.get("nextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!("case {case:?}: a page of one of several entries must carry a nextToken, got {page:?}")
        })
        .to_string()
}

/// One read presented with a token of its OWN, minted while walking ANOTHER
/// sequence, and the word the shared refusal names the differing scope member
/// with.
struct OtherSequenceRow {
    case: &'static str,
    operation: &'static str,
    /// The request whose first page of one entry mints the token.
    minting: Value,
    /// The request that replays that token while selecting another sequence.
    replaying: Value,
    /// What the scope member that differs is NAMED in the refusal.
    names: &'static str,
}

fn other_sequence_rows() -> Vec<OtherSequenceRow> {
    let filtered = json!({
        "features": ["RI_SHARING"],
        "filters": [{ "name": "PREFERENCE_KEY", "value": PREFERENCE_KEYS }],
    });
    vec![
        OtherSequenceRow {
            case: "the preference walk, replayed on another feature",
            operation: "GetBillingPreferences",
            minting: json!({ "features": ["RI_SHARING"] }),
            replaying: json!({ "features": ["CREDIT_SHARING"] }),
            names: "feature",
        },
        OtherSequenceRow {
            case: "the preference walk, replayed with a filter added",
            operation: "GetBillingPreferences",
            minting: json!({ "features": ["RI_SHARING"] }),
            replaying: filtered.clone(),
            names: "set of filters",
        },
        OtherSequenceRow {
            case: "the preference walk, replayed with its filter dropped",
            operation: "GetBillingPreferences",
            minting: filtered,
            replaying: json!({ "features": ["RI_SHARING"] }),
            names: "set of filters",
        },
        OtherSequenceRow {
            case: "the view walk, replayed with the ARNs selected",
            operation: "ListBillingViews",
            minting: json!({}),
            replaying: json!({ "arns": [LOWER_CUSTOM_ARN, PRIMARY_ARN, UPPER_CUSTOM_ARN] }),
            names: "set of billing view ARNs",
        },
        OtherSequenceRow {
            case: "the view walk, replayed with the view types selected",
            operation: "ListBillingViews",
            minting: json!({}),
            replaying: json!({ "billingViewTypes": ["CUSTOM"] }),
            names: "set of billing view types",
        },
        OtherSequenceRow {
            case: "the view walk, replayed with the owner account named",
            operation: "ListBillingViews",
            minting: json!({}),
            replaying: json!({ "ownerAccountId": ACCOUNT_ID }),
            names: "owner account",
        },
    ]
}

/// The token a read minted while walking one sequence resumes THAT walk, and is
/// refused — in one sentence naming the member that differs — by a request
/// selecting any other, whichever of the two reads answers.
#[tokio::test]
async fn a_token_of_another_sequence_is_refused_by_the_one_shared_rule() {
    let router = world().await;

    for row in other_sequence_rows() {
        let case = row.case;
        let token = issued_token(&router, row.operation, &row.minting, case).await;

        // The sequence the token IS a cut point of resumes, which is the same
        // shared acceptance rule answering `Cursor`.
        let mut resumed = row.minting.clone();
        resumed["maxResults"] = json!(1);
        resumed["nextToken"] = json!(token.clone());
        let (status, page) = call(&router, row.operation, &resumed).await;
        let reported = entries(row.operation, &page);
        assert_eq!(
            (status, reported.len()),
            (200, 1),
            "case {case:?}: expected the minting walk to resume with one further entry, \
             got {status} {page:?}"
        );

        // The same token under a request that selects another sequence.
        let mut replayed = row.replaying.clone();
        replayed["maxResults"] = json!(1);
        replayed["nextToken"] = json!(token);
        let (status, refused) = call(&router, row.operation, &replayed).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} {refused:?}"
        );
        let why = format!("the pagination token was issued for another {}", row.names);
        assert_eq!(
            refused["message"].as_str(),
            Some(format!("nextToken: {why}").as_str()),
            "case {case:?}: expected the shared refusal naming {:?}, got {refused:?}",
            row.names
        );
        assert_eq!(
            refused["reason"].as_str(),
            Some(FIELD_VALIDATION_FAILED),
            "case {case:?}: expected the reason for a member read back and refused, \
             got {refused:?}"
        );
        assert_eq!(
            (
                refused["fieldList"][0]["name"].as_str(),
                refused["fieldList"][0]["message"].as_str()
            ),
            (Some("nextToken"), Some(why.as_str())),
            "case {case:?}: expected the fieldList to name nextToken and why, got {refused:?}"
        );
    }
}

/// A token is bound to the READ that minted it: neither read takes back the
/// other's, and both refuse it with the one unreadable-token refusal — the same
/// message, reason and offending field.
#[tokio::test]
async fn neither_read_takes_back_the_other_reads_token() {
    let router = world().await;

    let preference_walk = json!({ "features": ["RI_SHARING"] });
    let view_walk = json!({});
    let preference_token = issued_token(
        &router,
        "GetBillingPreferences",
        &preference_walk,
        "the preference walk",
    )
    .await;
    let view_token = issued_token(&router, "ListBillingViews", &view_walk, "the view walk").await;

    let rows: Vec<(&str, &str, &Value, &str)> = vec![
        (
            "the preference read handed the view read's token",
            "GetBillingPreferences",
            &preference_walk,
            &view_token,
        ),
        (
            "the view read handed the preference read's token",
            "ListBillingViews",
            &view_walk,
            &preference_token,
        ),
    ];

    let mut refusals: Vec<(&str, Value)> = Vec::new();
    for (case, operation, walk, token) in rows {
        let mut request = walk.clone();
        request["maxResults"] = json!(1);
        request["nextToken"] = json!(token);
        let (status, refused) = call(&router, operation, &request).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} {refused:?}"
        );
        refusals.push((
            case,
            json!({
                "message": refused["message"].clone(),
                "reason": refused["reason"].clone(),
                "field": refused["fieldList"][0]["name"].clone(),
                "why": refused["fieldList"][0]["message"].clone(),
            }),
        ));
    }

    let expected = json!({
        "message": PAGE_TOKEN_REFUSAL,
        "reason": CANNOT_PARSE,
        "field": "nextToken",
        "why": PAGE_TOKEN_FIELD_REFUSAL,
    });
    for (case, refusal) in &refusals {
        assert_eq!(
            refusal, &expected,
            "case {case:?}: expected the one unreadable-token refusal ({expected:?}), \
             got {refusal:?}"
        );
    }
}

/// The preference read's token carries the SHARED payload — the name of the
/// read that minted it, then one field per scope member ahead of the cursor —
/// under the shared authenticator, spelled in the base64 its modeled
/// `PreferenceKey` cursor needs.
#[tokio::test]
async fn the_preference_reads_token_carries_the_shared_payload() {
    /// How many characters a hex SHA-256 digest is written in: the width of the
    /// filter-scope field, whatever the request's filters are.
    const DIGEST_CHARS: usize = 64;
    /// What separates the fields of a scoped payload
    /// (`state::PAGE_TOKEN_FIELD_SEPARATOR`).
    const FIELD: char = '#';
    /// What separates the minting read's name from its payload
    /// (`state::encode_page_token`).
    const READ: char = '\u{0}';

    let router = world().await;
    let case = "a first page of one preference key";
    let token = issued_token(
        &router,
        "GetBillingPreferences",
        &json!({ "features": ["RI_SHARING"] }),
        case,
    )
    .await;

    let bytes = ::aws_smithy_types::base64::decode(&token)
        .unwrap_or_else(|error| panic!("case {case:?}: expected base64, got {token:?} ({error})"));
    assert!(
        bytes.len() > AUTHENTICATOR_BYTES,
        "case {case:?}: expected an authenticator and a cursor, got {} byte(s)",
        bytes.len()
    );
    let cursor = String::from_utf8(bytes[AUTHENTICATOR_BYTES..].to_vec()).unwrap_or_else(|error| {
        panic!("case {case:?}: expected a readable cursor behind the authenticator ({error})")
    });

    let expected_prefix = format!("GetBillingPreferences{READ}RI_SHARING{FIELD}");
    let scope_and_cursor = cursor.strip_prefix(&expected_prefix).unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected the shared payload to open with {expected_prefix:?}, \
             got {cursor:?}"
        )
    });
    let (digest, boundary) = scope_and_cursor.split_once(FIELD).unwrap_or_else(|| {
        panic!("case {case:?}: expected a filter-scope field ahead of the cursor, got {cursor:?}")
    });
    assert!(
        digest.len() == DIGEST_CHARS && digest.chars().all(|digit| digit.is_ascii_hexdigit()),
        "case {case:?}: expected a {DIGEST_CHARS}-character filter scope, got {digest:?}"
    );
    assert_eq!(
        boundary, PREFERENCE_KEYS[0],
        "case {case:?}: expected the cursor to be the key the page ended on, got {cursor:?}"
    );
}
