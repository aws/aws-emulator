// SPDX-License-Identifier: CC0-1.0

//! The ONE 64-bit value this service derives from a string, driven through BOTH operations
//! that depend on it.
//!
//! RULE: a listing's `nextToken` resumes at the key whose own 64-bit value the token
//! carries, and a request served at a published endpoint address falls in the revision
//! share its own 64-bit value — drawn from the id of the response it is answered under —
//! lands in. Both values come from one derivation
//! (`state::stable_u64`), so the pagination cursor's validator and the endpoint data
//! plane's traffic draw cannot disagree about what a string is worth.
//!
//! Nothing here is about a NEW response: both sides answered this way before the
//! derivation was stated once, and this suite is what keeps them answering alike. The
//! cursor side is driven through `ListWebFunctions` (the tokens it mints, and tokens minted
//! from the shared value and handed back to it); the draw side through a request served at
//! an endpoint's own published address, whose two revisions are told apart by what their
//! code answers.

use serde_json::{json, Value};

use service_com_amazonaws_lambdaweb_lambdaweb::state::endpoint_plane::serve_request;
use service_com_amazonaws_lambdaweb_lambdaweb::state::service_state;
use service_com_amazonaws_lambdaweb_lambdaweb::state::{
    decode_cursor, encode_cursor, stable_u64, FunctionKey,
};

use super::endpoint_data_plane::{
    is_the_saturation_answer, poll_until_revision_active, REQUEST_ID_HEADER,
};
use super::revision_build_outcome::{archive, create_bucket, stage_object, BUCKET};
use super::web_function_endpoint::poll_until_active;
use super::web_function_lifecycle::{build_config, role_arn, Emulator};

/// The region every request here signs with.
const REGION: &str = "us-east-1";

/// The functions this suite lists, in the `functionName` order the store keys them in —
/// which is the order a page and the cursor minted from it are taken in. They differ in
/// length and in character class, because the derivation generalises over the string.
const NAMES: &[&str] = &["a-one", "b-two", "UPPER_and_lower-123", "d-four", "9"];

/// The page sizes every listing is walked with: one entry per page, a page holding some but
/// not all of them, and the largest page the model allows (`MaxResults` range 1..50).
const PAGE_SIZES: &[u32] = &[1, 2, 50];

/// `NAMES` in the order the store reports them.
fn stored_order() -> Vec<String> {
    let mut sorted: Vec<String> = NAMES.iter().map(|name| (*name).to_string()).collect();
    sorted.sort();
    sorted
}

/// `POST /web-functions` — one page of `ListWebFunctions`, resumed by `next_token` when one
/// is given.
async fn list_page(
    emulator: &Emulator,
    page_size: u32,
    next_token: Option<&str>,
    case: &str,
) -> (Vec<String>, Option<String>) {
    let mut body = json!({ "maxResults": page_size });
    if let Some(token) = next_token {
        body["nextToken"] = json!(token);
    }
    let reply = emulator
        .send("POST", "/web-functions", REGION, Some(body))
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case}: ListWebFunctions expected 200, got {} with {:?}",
        reply.status, reply.body
    );
    let names = reply
        .field("functions")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case}: functions is required, got {:?}", reply.body))
        .iter()
        .map(|summary| {
            summary
                .get("functionName")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case}: a summary has no functionName: {summary:?}"))
                .to_string()
        })
        .collect();
    (names, reply.string("nextToken"))
}

/// `PUT /web-functions` with no revision configuration of its own: the cursor side needs
/// stored functions and nothing else.
async fn create_bare(emulator: &Emulator, name: &str) {
    let reply = emulator
        .send(
            "PUT",
            "/web-functions",
            REGION,
            Some(json!({ "functionName": name })),
        )
        .await;
    assert_eq!(
        reply.status, 202,
        "creating {name:?}: expected 202, got {} with {:?}",
        reply.status, reply.body
    );
}

/// RULE, the cursor side: the `nextToken` a listing hands out carries the 64-bit value of
/// the key the next page resumes at, and a token carrying that value resumes exactly there —
/// even when the key has since moved to another index, which is what the value, rather than
/// the index, is in the token for.
///
/// The rows span the page sizes a listing is walked with, every resume point in the listing,
/// and both forms a token's index can take: the index the key is at, and a stale index it
/// is no longer at.
#[tokio::test]
async fn a_listing_resumes_at_the_key_whose_shared_digest_its_token_carries() {
    let emulator = Emulator::new();
    for name in NAMES {
        create_bare(&emulator, name).await;
    }
    let order = stored_order();

    // Every token this listing mints names the next key by the shared value.
    for page_size in PAGE_SIZES {
        let case = format!("page size {page_size}");
        let mut taken = 0usize;
        let mut next_token: Option<String> = None;
        loop {
            let (names, token) = list_page(&emulator, *page_size, next_token.as_deref(), &case)
                .await;
            let expected: Vec<String> = order
                .iter()
                .skip(taken)
                .take(usize::try_from(*page_size).expect("a page size fits a usize"))
                .cloned()
                .collect();
            assert_eq!(
                names, expected,
                "case {case}: expected the page {expected:?} from index {taken}, got {names:?}"
            );
            taken += names.len();
            match token {
                None => {
                    assert_eq!(
                        taken,
                        order.len(),
                        "case {case}: the walk ended after {taken} of {} functions",
                        order.len()
                    );
                    break;
                }
                Some(token) => {
                    let cursor = decode_cursor(&token).unwrap_or_else(|| {
                        panic!("case {case}: {token:?} is not a cursor this service mints")
                    });
                    let resume_key = &order[taken];
                    assert_eq!(
                        cursor.digest,
                        stable_u64(resume_key),
                        "case {case}: the token {token:?} must carry the value of {resume_key:?} \
                         ({}), got {}",
                        stable_u64(resume_key),
                        cursor.digest
                    );
                    assert_eq!(
                        cursor.offset, taken,
                        "case {case}: the token {token:?} must resume at index {taken}, got {}",
                        cursor.offset
                    );
                    next_token = Some(token);
                }
            }
        }
    }

    // A token minted from the shared value resumes at that key — at the index the key is
    // at, and at an index it is not at, where only the value can find it.
    for (index, key) in order.iter().enumerate() {
        let stale = (index + 2).min(order.len());
        for (offset_case, offset) in [("the key's own index", index), ("a stale index", stale)] {
            for page_size in PAGE_SIZES {
                let case = format!("{key:?} by {offset_case} at page size {page_size}");
                let token = encode_cursor(key, offset);
                let (names, _) = list_page(&emulator, *page_size, Some(&token), &case).await;
                let expected: Vec<String> = order
                    .iter()
                    .skip(index)
                    .take(usize::try_from(*page_size).expect("a page size fits a usize"))
                    .cloned()
                    .collect();
                assert_eq!(
                    names, expected,
                    "case {case}: a token carrying the value of {key:?} must resume there, \
                     expected {expected:?}, got {names:?}"
                );
            }
        }
    }
}

/// The key the two revisions below are both built from: a Node.js server that answers from
/// its own environment, so the revision that served a request is read off the answer.
const PACKAGE_KEY: &str = "shared-digest-draw.zip";

/// The two revisions' values of the `REVISION` environment variable the package's code
/// below answers from, in the order the endpoint weights them.
const REVISION_NAMES: [&str; 2] = ["alpha", "beta"];

/// An even split: each revision serves half of the endpoint's traffic, so which half a
/// request falls in is decided by its draw alone.
const SHARE: i64 = 50;

/// How many requests the draw is read over. Each one is checked against the value derived
/// from the id of the response it was answered under, so one would already pin the
/// derivation; several cover both shares.
const REQUESTS: usize = 10;

/// A deployment package whose code answers from the environment its revision was configured
/// with, which is how a served answer names the revision that produced it.
fn naming_application() -> Vec<u8> {
    archive(&[(
        "index.js",
        br#"
const http = require('http');
http.createServer((req, res) => {
  res.writeHead(200, { 'content-type': 'text/plain' });
  res.end('served by ' + (process.env.REVISION || 'nothing'));
}).listen(Number(process.env.PORT) || 8080);
"#,
    )])
}

/// The body the revision configured with `revision_name` answers with.
fn served_by(revision_name: &str) -> String {
    format!("served by {revision_name}")
}

/// One request to a published endpoint address, answered by the decision the core's
/// listener serves there, reporting the status, the id of the response and its body.
///
/// Every suite in this crate shares this process's ceiling on how many web function runs it
/// serves at once, so a request shed at that ceiling is a fact about the process rather than
/// about the endpoint: it is asked again, which is what the sentence such an answer carries
/// tells a client to do. It looks again until the endpoint itself answered, or until a
/// deadline far longer than one run takes has passed.
async fn answered_at(
    emulator: &Emulator,
    function_name: &str,
    endpoint_name: &str,
) -> (u16, String, String) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        let request = ::http::Request::builder()
            .method("GET")
            .uri("/")
            .body(Vec::new())
            .expect("a well-formed request");
        let state = service_state(&**emulator.engine()).expect("this service's store");
        let answered = serve_request(
            &state,
            &FunctionKey::new(REGION, function_name),
            endpoint_name,
            &request,
        )
        .await;
        if !is_the_saturation_answer(&answered) || std::time::Instant::now() >= deadline {
            let request_id = answered
                .headers()
                .get(REQUEST_ID_HEADER)
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default()
                .to_string();
            let status = answered.status().as_u16();
            let body = String::from_utf8_lossy(answered.body()).to_string();
            return (status, request_id, body);
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}

/// RULE, the draw side: a request served at a published endpoint address falls in the
/// revision share its own 64-bit value lands in — the value derived from the id of the
/// response it is answered under, the same derivation a list cursor validates its resume key
/// with. So the revision whose code answered a request is the one the request's own value
/// picks, and that is decided per request rather than by any counter the store keeps.
#[tokio::test]
async fn a_served_request_falls_in_the_share_its_shared_digest_draw_lands_in() {
    let emulator = Emulator::with_object_store();
    create_bucket(&emulator).await;
    stage_object(&emulator, PACKAGE_KEY, naming_application()).await;

    let name = "shared-digest-draw";
    let created = emulator
        .send(
            "PUT",
            "/web-functions",
            REGION,
            Some(json!({
                "functionName": name,
                "revisionConfig": {
                    "buildConfig": build_config("nodejs24.x", BUCKET, PACKAGE_KEY, None),
                    "serviceConfig": {
                        "executionRoleArn": role_arn(name),
                        "environmentVariables": { "REVISION": REVISION_NAMES[0] },
                    },
                },
            })),
        )
        .await;
    assert_eq!(
        created.status, 202,
        "CreateWebFunction expected 202, got {} with {:?}",
        created.status, created.body
    );
    let first = created
        .field("revision")
        .and_then(|revision| revision.get("revisionId"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!(
                "the create reports its initial revision, got {:?}",
                created.body
            )
        })
        .to_string();

    let added = emulator
        .send(
            "POST",
            &format!("/web-functions/{name}/revisions"),
            REGION,
            Some(json!({
                "buildConfig": build_config("nodejs24.x", BUCKET, PACKAGE_KEY, None),
                "serviceConfig": {
                    "executionRoleArn": role_arn(name),
                    "environmentVariables": { "REVISION": REVISION_NAMES[1] },
                },
            })),
        )
        .await;
    assert_eq!(
        added.status, 202,
        "CreateWebFunctionRevision expected 202, got {} with {:?}",
        added.status, added.body
    );
    let second = added
        .string("revisionId")
        .unwrap_or_else(|| panic!("the create reports the new revision, got {:?}", added.body));

    // Only a revision that is `Active` is "ready to serve traffic", so both builds have to
    // have settled before what the endpoint SERVES is about the draw.
    poll_until_revision_active(&emulator, name, &first).await;
    poll_until_revision_active(&emulator, name, &second).await;

    let endpoint_name = "split";
    let endpoint = emulator
        .send(
            "PUT",
            &format!("/web-functions/{name}/endpoints"),
            REGION,
            Some(json!({
                "endpointName": endpoint_name,
                "endpointType": "HomeRegion",
                // The endpoint handles its own authorization, so a request here presents no
                // credential, and its routing is fixed rather than following the latest
                // revision — the weights below are what it serves.
                "authType": "ApplicationManaged",
                "autoDeploymentMode": "Disabled",
                "revisionWeights": [
                    { "revisionId": &first, "weight": SHARE },
                    { "revisionId": &second, "weight": SHARE },
                ],
            })),
        )
        .await;
    assert_eq!(
        endpoint.status, 202,
        "CreateWebFunctionEndpoint expected 202, got {} with {:?}",
        endpoint.status, endpoint.body
    );
    poll_until_active(&emulator, name, endpoint_name).await;

    let total = u64::try_from(SHARE * 2).expect("the weights are positive");
    let mut named: Vec<String> = Vec::new();
    for attempt in 0..REQUESTS {
        let (status, request_id, body) = answered_at(&emulator, name, endpoint_name).await;
        let case = format!("request {attempt}");
        assert_eq!(
            status, 200,
            "case {case}: expected the revision's own answer, got {status} with {body:?}"
        );
        assert!(
            !request_id.is_empty() && !named.contains(&request_id),
            "case {case}: every answer names its own response in its {REQUEST_ID_HEADER} header, \
             got {request_id:?} among {named:?}"
        );
        named.push(request_id.clone());
        // The shares are the weights above, walked in the order the endpoint carries them,
        // and the draw is the response id's own value under the one derivation.
        let draw = stable_u64(&request_id);
        let expected = if draw % total < u64::try_from(SHARE).expect("the weight is positive") {
            REVISION_NAMES[0]
        } else {
            REVISION_NAMES[1]
        };
        assert_eq!(
            body,
            served_by(expected),
            "case {case}: the response {request_id:?} draws {draw}, which falls in the share of \
             {expected:?}, got {body:?}"
        );
    }
}
