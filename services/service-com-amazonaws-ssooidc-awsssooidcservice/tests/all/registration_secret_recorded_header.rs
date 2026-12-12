// SPDX-License-Identifier: CC0-1.0

//! WHERE the protected header of a `RegisterClient` secret sits, read off the service's own
//! model FILE rather than transcribed into this suite.
//!
//! RULE: a registration's `clientSecret` is the secret material the service drew for that
//! registration followed by the base64url of its compact-JWS protected header — the header
//! is the value's LAST segment, the material stands AHEAD of it, and the header decodes to
//! a JSON object naming the key the secret was authenticated under and the MAC algorithm
//! that authenticated it, in that member order. Only the material and the epoch second the
//! `kid` names its key by vary from one issued secret to the next.
//!
//! The form is the one AWS publishes for such a value, and this suite reads it where it is
//! published instead of restating it: the `CreateToken` examples of this service's model
//! (`smithy_query(query="operation",operation="CreateToken")`, `smithy.api#examples`, whose
//! `clientId`/`clientSecret` are a `RegisterClient`-issued pair) are parsed out of
//! `smithy-model/*.json` at test time, the header segment is LOCATED in the example by
//! decoding alone, and every secret the service then mints is required to carry its own
//! header in the same PLACE and with the same member order. `ClientSecret` is a bare
//! `@sensitive` string with no `@length` and no `@pattern`
//! (`smithy_query(query="shape",shape="ClientSecret")`), so the example is the whole of
//! what AWS states about the value's shape, and the material and the key's creation instant
//! are what the service draws per registration — no case here expects a recorded secret.
//!
//! The suites beside this one assert the rest of the pair, and none of it is restated
//! here: that each member wears its own form over a table of Regions
//! (`registration_credential_form.rs`), the header template compared byte for byte against
//! a secret's tail over a table of registration metadata, with the width floor the material
//! keeps and the service's own reader of the form
//! (`registration_secret_recorded_tail.rs`), what a registration may publish
//! (`registration_secret_publishes_no_key_material.rs`) and the binding of the pair to its
//! registration (`client_secret_binding.rs`). What is left to THIS suite is the one thing
//! none of them can carry: the form taken from the model FILE, and the PLACE the header
//! sits in across the Regions a registration can be made at.
//!
//! Every case drives the service through the router the production emulator serves, using
//! the harness the device-flow suite beside this file builds.

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde_json::{json, Value};

use service_com_amazonaws_ssooidc_awsssooidcservice as ssooidc;
use service_common::jwt::decode_base64url;
use ssooidc::state::CLIENT_SECRET_ALGORITHM;

use crate::device_authorization_flow::{text, Emulator};

/// The members the protected header of a registration secret names: the two of the header
/// this service's own model publishes for such a secret
/// (`smithy_query(query="operation",operation="CreateToken")`, `smithy.api#examples`) —
/// `{"kid":…,"alg":…}`. Written out as the SET to compare the published header against; the
/// ORDER the two appear in is taken from that header's own text and not from this list.
const HEADER_MEMBERS: [&str; 2] = ["kid", "alg"];

/// The Regions the table spans: a request's Region is the one its SigV4 credential scope
/// names, and where the header sits may not vary with it. The metadata a registration
/// carries is varied by the suite beside this one, so the rows here vary the Region alone.
const REGIONS: [&str; 3] = ["us-east-1", "eu-central-1", "ap-southeast-2"];

/// The registration every row makes: the required members and nothing else, so what differs
/// from row to row is the Region alone.
fn registration() -> Value {
    json!({"clientName": "aws-cli", "clientType": "public"})
}

/// The one Smithy model of this crate, as it ships beside the sources.
fn model_path() -> PathBuf {
    let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("smithy-model");
    let mut models: Vec<PathBuf> = std::fs::read_dir(&directory)
        .unwrap_or_else(|error| panic!("no model directory at {directory:?}: {error}"))
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            (path.extension()? == "json").then_some(path)
        })
        .collect();
    models.sort();
    assert_eq!(
        models.len(),
        1,
        "expected one Smithy model beside the sources, got {models:?}"
    );
    models.remove(0)
}

/// Every `clientSecret` the model writes out as a STRING: the secret of the
/// `RegisterClient`-issued pair its `CreateToken` examples carry. The member declarations
/// of the same name are objects and are not values, so only strings are collected, and the
/// search is over the whole document rather than over a path this suite would have to
/// restate.
fn published_client_secrets(value: &Value, found: &mut BTreeSet<String>) {
    match value {
        Value::Object(members) => {
            for (member, value) in members {
                if member == "clientSecret" {
                    if let Some(secret) = value.as_str() {
                        found.insert(secret.to_string());
                    }
                }
                published_client_secrets(value, found);
            }
        }
        Value::Array(items) => {
            for item in items {
                published_client_secrets(item, found);
            }
        }
        _ => {}
    }
}

/// The `clientSecret` values this service's model publishes, each a row of the table below.
fn model_example_secrets() -> Vec<String> {
    let path = model_path();
    let document: Value = ::serde_json::from_slice(
        &std::fs::read(&path).unwrap_or_else(|error| panic!("cannot read {path:?}: {error}")),
    )
    .unwrap_or_else(|error| panic!("{path:?} is no JSON document: {error}"));
    let mut found = BTreeSet::new();
    published_client_secrets(&document, &mut found);
    assert!(
        !found.is_empty(),
        "the model publishes no clientSecret to read the form off: {path:?}"
    );
    found.into_iter().collect()
}

/// The protected header `segment` decodes to, or `None` when it decodes to no such header:
/// a JSON object carrying the `kid` the rule names, so a random segment that happens to
/// decode to some other object is not read as one.
fn decoded_header(segment: &str) -> Option<Value> {
    let decoded = decode_base64url(segment)?;
    ::serde_json::from_slice::<Value>(&decoded)
        .ok()
        .filter(|value| value.get("kid").is_some_and(Value::is_string))
}

/// The protected-header segment of `client_secret`, located by DECODING alone: the shortest
/// suffix of the value that decodes to a protected header. This suite writes out no segment
/// width, so what it compares is the PLACE the header sits in, not an arithmetic the minter
/// and it would both have to agree on.
fn header_segment(case: &str, client_secret: &str) -> (String, Value) {
    (1..=client_secret.len())
        .find_map(|width| {
            let segment = client_secret.get(client_secret.len().checked_sub(width)?..)?;
            decoded_header(segment).map(|header| (segment.to_string(), header))
        })
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: no suffix of the clientSecret decodes to a protected header: \
                 {client_secret:?}"
            )
        })
}

/// The width and the header of the shortest PREFIX of `client_secret` that decodes to a
/// protected header, or `None` where no prefix does — which is what a value carrying its
/// header at the END has, and what a value that leads with it does not.
fn leading_header(client_secret: &str) -> Option<(usize, Value)> {
    (1..=client_secret.len())
        .find_map(|width| decoded_header(client_secret.get(..width)?).map(|header| (width, header)))
}

/// What a secret states and where it states it: the header is the value's LAST segment,
/// material stands ahead of it, and the header names exactly the two published members in
/// the published order. Reports the segment, the header's own text and the object it
/// decodes to, so a minted secret can be compared with the published one member by member.
fn assert_header_last(case: &str, client_secret: &str) -> (String, String, Value) {
    let (segment, header) = header_segment(case, client_secret);
    let members: BTreeSet<&str> = header
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: the header is no object: {header}"))
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        members,
        HEADER_MEMBERS.into_iter().collect::<BTreeSet<&str>>(),
        "case {case:?}: expected a protected header of exactly {HEADER_MEMBERS:?}, got {header}"
    );
    assert!(
        client_secret.ends_with(&segment),
        "case {case:?}: expected the protected header at the END of the value, got \
         {client_secret:?} against {segment:?}"
    );
    let leading = leading_header(client_secret);
    assert!(
        leading.is_none(),
        "case {case:?}: the value LEADS with a protected header instead of carrying it last: \
         {leading:?} in {client_secret:?}"
    );
    let material = &client_secret[..client_secret.len() - segment.len()];
    assert!(
        !material.is_empty(),
        "case {case:?}: the value carries no material ahead of its protected header: \
         {client_secret:?}"
    );
    let decoded = decode_base64url(&segment)
        .unwrap_or_else(|| panic!("case {case:?}: the header segment {segment:?} is no base64url"));
    let text = String::from_utf8(decoded)
        .unwrap_or_else(|error| panic!("case {case:?}: the header is no text: {error}"));
    (segment, text, header)
}

/// The `kid` a protected header names its key by.
fn key_id(case: &str, header: &Value) -> String {
    header["kid"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no kid in the protected header {header}"))
        .to_string()
}

/// RULE (above): the pair AWS publishes for a registration carries its protected header as
/// the LAST segment of the secret, with material ahead of it — so every case below is a
/// comparison with the published form and not with this implementation, the member order
/// and the algorithm included.
#[test]
fn every_secret_the_model_publishes_carries_its_protected_header_last() {
    for secret in model_example_secrets() {
        let case = format!("the model's published secret {secret:?}");
        let (_, header_text, header) = assert_header_last(&case, &secret);
        assert_eq!(
            header["alg"].as_str(),
            Some(CLIENT_SECRET_ALGORITHM),
            "case {case:?}: the published header names an algorithm this service does not \
             authenticate secrets with: {header_text:?}"
        );
    }
}

/// RULE (above): every registration is answered with a secret carrying its own protected
/// header in that same PLACE and with that same member order, whichever Region it was
/// addressed to.
#[tokio::test]
async fn every_registration_secret_carries_its_protected_header_where_the_model_does() {
    // The published headers, each as its own text beside the key id it names: the template
    // every minted header is compared against, read off the model and not written out.
    let published: Vec<(String, String)> = model_example_secrets()
        .iter()
        .map(|secret| {
            let case = "the model's published secret";
            let (_, header_text, header) = assert_header_last(case, secret);
            let published_key_id = key_id(case, &header);
            (header_text, published_key_id)
        })
        .collect();
    let emulator = Emulator::new();

    for region in REGIONS {
        let case = format!("a registration made in {region}");
        let (status, response) = emulator
            .post("/client/register", region, &registration())
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {response}"
        );
        let client_secret = text(&response, "clientSecret");
        let (_, header_text, header) = assert_header_last(&case, &client_secret);

        // The header is the published one member by member: the same text, with the epoch
        // second this key was created in place of the published one. That is what pins the
        // member ORDER and the algorithm to the model rather than to a template written out
        // here.
        let minted_key_id = key_id(&case, &header);
        assert!(
            published.iter().any(|(published_header, published_key_id)| {
                published_header.replace(published_key_id, &minted_key_id) == header_text
            }),
            "case {case:?}: the protected header {header_text:?} is not the published header \
             with this key's own id in it: {published:?}"
        );
    }
}
