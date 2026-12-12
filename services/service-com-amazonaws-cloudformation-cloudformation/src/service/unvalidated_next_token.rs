// SPDX-License-Identifier: CC0-1.0

//! The `NextToken` of the ONE paginated read of this service that does not validate it.
//!
//! ## The rule
//!
//! `DescribeChangeSet` pages its `Changes`
//! (`@paginated(inputToken: NextToken, outputToken: NextToken, items: Changes)`) and declares
//! exactly one error for the read — `ChangeSetNotFoundException`, about the change set. The
//! value on that member is not held to anything: the recorded answers for a token this
//! service could never have issued, and for one past the member's own declared maximum, are
//! both the FIRST page of the change set's changes. So the member decides only WHERE the walk
//! resumes — a token the read issued resumes exactly there
//! ([`crate::state::paginate_in_resuming_what_it_can`]) — and a value naming no position
//! leaves the read answering from the beginning.
//!
//! Every OTHER paginated read of this service keeps its own answer: a value they never issued
//! is refused (`<token> is not a valid NextToken`), and a value past the declared maximum is
//! refused by the member's own constraint.
//!
//! ## Why it is applied here
//!
//! The member's `@length` is the MODEL's, checked by the framework's constraint walk before
//! any handler runs, and no seam lets a service accept a value that walk refuses: `
//! Service::override_refusal` can only reword one. What this module does instead is drop that
//! member from the request before the walk reads it — exactly when the value is one the
//! member's own bound would refuse, and only for this one read — so the request the walk sees
//! is the request naming no token, which is the read whose answer AWS gives: the first page.
//! Nothing else of the request is touched; every other pair travels byte for byte, as the
//! shared query normalisation of this tree rewrites one
//! ([`::service_common::query_timestamps`] does the same for a query-bound instant).

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_types::body::SdkBody;
use ::smithy_server_runtime::{Operation, ServerHttpProtocol};

/// The member this read pages on, as an awsQuery request binds it.
const NEXT_TOKEN_MEMBER: &str = "NextToken";

/// The bounds the model declares for it: `DescribeChangeSetInput$NextToken` targets
/// `NextToken`, whose `@length` is `1..1024`
/// (`smithy_query(query="operation", operation="DescribeChangeSet")`).
///
/// A value outside them is one the constraint walk would refuse, and the recorded answer for
/// such a value is a page, so it is the set of values this module drops the member for.
const NEXT_TOKEN_LENGTH: ::std::ops::RangeInclusive<usize> = 1..=1024;

/// `req` with its `NextToken` dropped, for a `DescribeChangeSet` request carrying a value the
/// member's own bound would refuse; `None` for every other request — another operation, no
/// token at all, and a value within the bound, each of which is served exactly as it arrived.
pub fn without_a_token_the_read_does_not_validate(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<RtRequest> {
    let key = protocol.routing_key(req).ok()?;
    if key != <crate::ops::describe_change_set::DescribeChangeSet<()> as Operation>::NAME {
        return None;
    }
    let body = req.body().bytes()?;
    let form = ::std::str::from_utf8(body).ok()?;
    let dropped = form_without_the_token(form)?;
    let mut served = req.try_clone()?;
    // A length the renderer advertised is corrected, so nothing downstream frames the
    // shortened body by the length the client sent.
    if served.headers().get("content-length").is_some() {
        let length = dropped.len().to_string();
        let _ = served.headers_mut().try_insert("content-length", length);
    }
    *served.body_mut() = SdkBody::from(dropped);
    Some(served)
}

/// `form` with every pair binding [`NEXT_TOKEN_MEMBER`] to a value outside
/// [`NEXT_TOKEN_LENGTH`] removed, or `None` when it binds no such value — so a request whose
/// token the member admits is never rebuilt.
///
/// The pair's NAME and VALUE are decoded as one `application/x-www-form-urlencoded` component,
/// which is how the framework's own query deserializer reads them, so this and the binding
/// downstream cannot disagree about what the client sent. Every pair that stays is copied
/// VERBATIM.
fn form_without_the_token(form: &str) -> Option<String> {
    let mut kept: Vec<&str> = Vec::new();
    let mut dropped = false;
    for pair in form.split('&') {
        let (raw_name, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
        let names_the_token =
            ::smithy_server_runtime::percent_decode(raw_name) == NEXT_TOKEN_MEMBER;
        let value = ::smithy_server_runtime::percent_decode(raw_value);
        if names_the_token && !NEXT_TOKEN_LENGTH.contains(&value.chars().count()) {
            dropped = true;
            continue;
        }
        kept.push(pair);
    }
    dropped.then(|| kept.join("&"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the member is dropped exactly for a value its own bound would refuse, and every
    /// other pair of the form is left byte for byte.
    #[test]
    fn only_a_value_the_member_does_not_admit_is_dropped() {
        let within = "q".repeat(*NEXT_TOKEN_LENGTH.end());
        let past = "q".repeat(NEXT_TOKEN_LENGTH.end() + 1);
        let far_past = "q".repeat(NEXT_TOKEN_LENGTH.end() * 4);
        // (case, the form a client sent, the form the read is served)
        let rows: Vec<(&str, String, Option<String>)> = vec![
            (
                "no token at all",
                "Action=DescribeChangeSet&ChangeSetName=a".to_string(),
                None,
            ),
            (
                "a token the member admits",
                format!("Action=DescribeChangeSet&NextToken={within}"),
                None,
            ),
            (
                "a token one character past the bound",
                format!("Action=DescribeChangeSet&NextToken={past}&StackName=s"),
                Some("Action=DescribeChangeSet&StackName=s".to_string()),
            ),
            (
                "a token far past the bound",
                format!("NextToken={far_past}&Action=DescribeChangeSet"),
                Some("Action=DescribeChangeSet".to_string()),
            ),
            (
                "a token bound empty",
                "Action=DescribeChangeSet&NextToken=&ChangeSetName=a".to_string(),
                Some("Action=DescribeChangeSet&ChangeSetName=a".to_string()),
            ),
            (
                "a bare key binding the member",
                "Action=DescribeChangeSet&NextToken&ChangeSetName=a".to_string(),
                Some("Action=DescribeChangeSet&ChangeSetName=a".to_string()),
            ),
            (
                // The member's name as a client may percent-encode it, over a value past the
                // bound: the pair is read decoded, so it is the same pair.
                "the member named through an escape",
                format!("Action=DescribeChangeSet&Next%54oken={past}"),
                Some("Action=DescribeChangeSet".to_string()),
            ),
            (
                // Another member whose name merely starts the same way is not this one.
                "another member of a similar name",
                format!("Action=DescribeChangeSet&NextTokenish={past}"),
                None,
            ),
        ];
        for (case, sent, expected) in rows {
            let answered = form_without_the_token(&sent);
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }
}
