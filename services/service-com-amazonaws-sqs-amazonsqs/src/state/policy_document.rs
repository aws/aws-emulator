// SPDX-License-Identifier: CC0-1.0

//! How a queue's access policy is WRITTEN OUT: the one rendering of a policy document this
//! service stores and therefore the one every read of the `Policy` attribute reports.
//!
//! A queue policy is not held as the caller's bytes: the document is read as the policy it
//! states and written back out in the policy language's own member order — the envelope's
//! `Version`, then `Id`, then `Statement`, and inside each statement the `Sid`, the `Effect`,
//! the principal element, the action element, the resource element and the `Condition` block,
//! which is the order the IAM JSON policy reference lays a statement out in — compact, with no
//! space between one member and the next. That is the document a client reads back after it
//! uploads one, diffs against the one the service emits, or feeds to a strict policy parser,
//! so every path that stores a policy renders through here and none of them can disagree:
//! the upload of the attribute ([`super::authorization::normalised_policy`]) and the document
//! a grant or a revoke leaves behind ([`super::Queue`]) alike.
//!
//! A member the policy language does not name keeps its place after the ones it does, in the
//! order the document carries it, so nothing a caller wrote is dropped by being rendered.

use super::*;

/// The member order a policy DOCUMENT is written out in, from the IAM JSON policy reference's
/// own layout of the grammar's top-level elements.
const DOCUMENT_MEMBER_ORDER: &[&str] = &[
    POLICY_VERSION_MEMBER,
    POLICY_ID_MEMBER,
    POLICY_STATEMENT_MEMBER,
];

/// The member order one STATEMENT is written out in, from the same layout: the statement id,
/// the effect, who it is about, what it is about, what it is on, and the conditions it holds
/// under. Each element is named in both its positive and its negated form, since a statement
/// states one of the two.
const STATEMENT_MEMBER_ORDER: &[&str] = &[
    POLICY_SID_MEMBER,
    "Effect",
    "Principal",
    "NotPrincipal",
    "Action",
    "NotAction",
    "Resource",
    "NotResource",
    "Condition",
];

/// `document` as this service writes a policy out, or the value's own compact JSON when it is
/// no policy document at all (only an object states one).
///
/// What the document STATES is left exactly as it states it: a member it does not carry is not
/// one the rendering invents, so a document uploaded without a policy language version or an id
/// reads back without one. Only where this service synthesises the whole document does it state
/// those members itself ([`super::Queue`]'s default queue policy).
pub fn rendered_policy_document(document: &::serde_json::Value) -> String {
    let Some(members) = document.as_object() else {
        return document.to_string();
    };
    rendered_members(members, DOCUMENT_MEMBER_ORDER, |name, value| {
        (name == POLICY_STATEMENT_MEMBER).then(|| rendered_statement_element(value))
    })
}

/// The `Statement` element written out: "a single statement or an array of statements", each
/// rendered in the statement member order.
fn rendered_statement_element(element: &::serde_json::Value) -> String {
    let ::serde_json::Value::Array(statements) = element else {
        return rendered_statement(element);
    };
    let rendered: Vec<String> = statements.iter().map(rendered_statement).collect();
    format!("[{}]", rendered.join(","))
}

/// One statement written out, or its own compact JSON when it is not the object a statement is.
fn rendered_statement(statement: &::serde_json::Value) -> String {
    match statement.as_object() {
        Some(members) => rendered_members(members, STATEMENT_MEMBER_ORDER, |_, _| None),
        None => statement.to_string(),
    }
}

/// `members` written out as a compact JSON object: the members `order` names first, in that
/// order, then every other member in the order the document carries it.
///
/// `rendered` writes the members that have a rendering of their own (the `Statement` element
/// carries statements, which are laid out in turn); every other member is its own compact JSON.
fn rendered_members(
    members: &::serde_json::Map<String, ::serde_json::Value>,
    order: &[&str],
    rendered: impl Fn(&str, &::serde_json::Value) -> Option<String>,
) -> String {
    let named = order
        .iter()
        .filter_map(|name| members.get_key_value(*name));
    let rest = members
        .iter()
        .filter(|(name, _)| !order.contains(&name.as_str()));
    let written: Vec<String> = named
        .chain(rest)
        .map(|(name, value)| {
            let value = rendered(name, value).unwrap_or_else(|| value.to_string());
            // The name through `serde_json` so a member name carrying a quote or a control
            // character is escaped exactly as the value beside it is.
            format!("{}:{value}", ::serde_json::Value::String(name.clone()))
        })
        .collect();
    format!("{{{}}}", written.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a document is written out in the policy language's member order, compact, whatever
    /// order and spacing it was parsed from — and nothing it carries is dropped.
    #[test]
    fn a_policy_document_is_written_out_in_the_policy_languages_member_order() {
        // (case, the document as it was parsed, the document as it is written out)
        let rows: Vec<(&str, ::serde_json::Value, &str)> = vec![
            (
                "an envelope whose members arrive in another order",
                ::serde_json::json!({
                    "Statement": [],
                    "Id": "",
                    "Version": "2008-10-17",
                }),
                r#"{"Version":"2008-10-17","Id":"","Statement":[]}"#,
            ),
            (
                "a statement whose members arrive in another order",
                ::serde_json::json!({
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Resource": "arn:aws:sqs:us-east-1:000000000000:q",
                        "Action": "sqs:SendMessage",
                        "Principal": {"AWS": "*"},
                        "Effect": "Allow",
                        "Sid": "one",
                    }],
                }),
                r#"{"Version":"2012-10-17","Statement":[{"Sid":"one","Effect":"Allow","Principal":{"AWS":"*"},"Action":"sqs:SendMessage","Resource":"arn:aws:sqs:us-east-1:000000000000:q"}]}"#,
            ),
            (
                "a statement written as the object rather than as a list",
                ::serde_json::json!({
                    "Statement": {"Action": "sqs:SendMessage", "Effect": "Deny"},
                }),
                r#"{"Statement":{"Effect":"Deny","Action":"sqs:SendMessage"}}"#,
            ),
            (
                "the negated elements and a condition block",
                ::serde_json::json!({
                    "Statement": [{
                        "Condition": {"Bool": {"aws:SecureTransport": "false"}},
                        "NotResource": "arn:aws:sqs:us-east-1:000000000000:q",
                        "NotAction": "sqs:SendMessage",
                        "NotPrincipal": {"AWS": "*"},
                        "Effect": "Deny",
                    }],
                }),
                r#"{"Statement":[{"Effect":"Deny","NotPrincipal":{"AWS":"*"},"NotAction":"sqs:SendMessage","NotResource":"arn:aws:sqs:us-east-1:000000000000:q","Condition":{"Bool":{"aws:SecureTransport":"false"}}}]}"#,
            ),
            (
                "a member the policy language does not name, which keeps its place after the \
                 ones it does",
                ::serde_json::json!({"Pad": "pp", "Version": "2008-10-17"}),
                r#"{"Version":"2008-10-17","Pad":"pp"}"#,
            ),
            (
                "a value that is no document at all",
                ::serde_json::json!(["not", "a", "document"]),
                r#"["not","a","document"]"#,
            ),
        ];
        for (case, parsed, expected) in rows {
            let actual = rendered_policy_document(&parsed);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected}, got {actual}"
            );
        }
    }

    /// RULE: the rendering is a fixed point — writing out a document this service already
    /// wrote out changes nothing.
    #[test]
    fn writing_out_a_rendered_document_leaves_it_as_it_is() {
        let document = ::serde_json::json!({
            "Version": "2008-10-17",
            "Id": "",
            "Statement": [{
                "Sid": "held",
                "Effect": "Allow",
                "Principal": {"AWS": "arn:aws:iam::000000000000:root"},
                "Action": "sqs:GetQueueAttributes",
                "Resource": "arn:aws:sqs:us-east-1:000000000000:q",
            }],
        });
        let once = rendered_policy_document(&document);
        let parsed: ::serde_json::Value = ::serde_json::from_str(&once)
            .unwrap_or_else(|error| panic!("the rendered document must parse: {once} ({error})"));
        let twice = rendered_policy_document(&parsed);
        assert_eq!(
            twice, once,
            "case rendering twice: expected {once}, got {twice}"
        );
    }
}
