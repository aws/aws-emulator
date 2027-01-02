// SPDX-License-Identifier: CC0-1.0

//! How a reader of this service resolves the ARN list its request carries into the SELECTION
//! the walk is taken over.
//!
//! Every reader that takes a list of resource ARNs answers the same four questions about it:
//! whether the list names anything at all ([`super::named_identifiers`]), whether it names more
//! resources than one request may name ([`super::too_many_identifiers`]), whether each entry is
//! an ARN of the resource the member documents — and, when it is, whether it names an account
//! other than the one the request is about ([`super::arn_names_other_account`]) — and which of
//! the surviving entries this regional endpoint could report a resource for at all. The first
//! three of those — the ADMISSION of the list — are stated here ONCE ([`admitted_arns`]), so no
//! two of those readers can refuse a list another answers; what differs between them is only
//! the member's name, the ARN parser the member documents and the refusal sentence that
//! parser's surface words, which is exactly what each reader passes in.
//!
//! The fourth — the SELECTION the walk is taken over — comes in the two forms this service's
//! readers have, each stated once on top of that admission: the set of inventory identifiers
//! the entries RESOLVE to ([`requested_identifiers`], for a reader keyed by a resource id) and
//! the set of ARNs themselves ([`requested_arns`], for a reader keyed by the ARN it reports a
//! resource under). A reader that needs the PARSED entries rather than a selection
//! (`get_ecs_service_recommendations`, whose candidates are the cluster/service pairs its ARNs
//! name) admits its list through [`admitted_arns`] and builds its own.
//!
//! Part of [`super`]'s one state module, in its own file so one concern lives in one place.

use super::*;

/// One entry of a reader's ARN list, as the ARN parser of that reader's surface read it: the
/// parts the shared rule decides the entry's fate by.
///
/// The parts are the same for every such reader because the questions asked of them are: the
/// ARN's ACCOUNT field decides whether the entry is refused as another account's
/// ([`super::arn_names_other_account`]) or selects nothing because it names no account at all
/// ([`super::arn_names_no_account`]), its REGION field decides whether this regional endpoint
/// could report the resource at all, and the IDENTIFIER is what the reader's selection is
/// membership in — the inventory key its walk compares, which is the resource id for a reader
/// keyed by one and the ARN's resource part for a reader keyed by that.
#[derive(Debug, Clone)]
pub struct RequestedArn<'a> {
    /// The ARN's account-id field, as the parser read it.
    pub account_id: &'a str,
    /// The ARN's region field, as the parser read it.
    pub region: &'a str,
    /// The identifier this entry resolves to in the reader's inventory.
    pub identifier: ::std::borrow::Cow<'a, str>,
}

/// The selection a reader's ARN list resolves to: the SET of inventory identifiers it names,
/// or `None` when it names none and so asks about the account's whole inventory in this
/// Region. `Err` carries the reason the request is refused with, for the caller to lift into
/// its own operation's `InvalidParameterValueException` channel.
///
/// The one rule for the whole crate, in four steps — the first three of them
/// [`admitted_arns`]'s, shared with every other reader of an ARN list whatever its selection
/// is, and the fourth this selection's own:
///
/// 1. A list the request leaves out and one it sends EMPTY both name no resource
///    ([`super::named_identifiers`]), so both ask about the whole inventory — which is what
///    keeps that case apart from the distinct one of a list that names only resources this
///    endpoint does not observe: THAT list names resources, and selects nothing.
/// 2. The model bounds no such list's length, so the service does: a request may name at most
///    the crate's ceiling ([`super::MAX_REQUESTED_IDENTIFIERS`]), so neither the answer nor the
///    per-identifier work that builds it can be sized by the length of the list a caller sent.
///    Refused before anything is parsed or allocated per identifier.
/// 3. Each entry has to be an ARN of the resource the member documents, so `parse` is the ARN
///    parser of that member's surface and anything it does not read is refused with
///    `invalid_arn_message`, the sentence that surface words for the condition. An entry whose
///    account field names ANOTHER account names a resource this request cannot report on, so it
///    is refused with the cross-account sentence the whole crate shares
///    ([`super::CROSS_ACCOUNT_MESSAGE`]).
/// 4. What survives is the selection: the identifiers of the entries this endpoint could report
///    a resource for — an ARN of another Region names a resource this regional endpoint does
///    not observe, and one whose account field is EMPTY names no account and so no resource OF
///    this account, so each selects nothing rather than being refused or resolved to this
///    Region's resource of the same id. It is a SET, so the order the entries arrived in and a
///    repeated entry name the same selection, which is also why it is the value a walk's page
///    tokens are minted for ([`super::selected_identifiers`]).
pub fn requested_identifiers(
    member: &str,
    invalid_arn_message: &str,
    arns: Option<&[String]>,
    account_id: &str,
    region: &str,
    parse: &dyn Fn(&str) -> Option<RequestedArn<'_>>,
) -> Result<Option<BTreeSet<String>>, String> {
    let Some(arns) = admitted_arns(member, invalid_arn_message, arns, account_id, &|arn| {
        parse(arn).map(|parsed| parsed.account_id.to_string())
    })?
    else {
        return Ok(None);
    };
    // Step 4 for a reader keyed by a resource id: every entry above parsed, so the parse here
    // reads each of them again and drops none — what it leaves out is only the entries this
    // endpoint reports no resource for.
    Ok(Some(
        arns.iter()
            .filter_map(|arn| parse(arn))
            .filter(|parsed| parsed.region == region && !arn_names_no_account(parsed.account_id))
            .map(|parsed| parsed.identifier.into_owned())
            .collect(),
    ))
}

/// The same rule for the other form this service's readers select by: the SELECTION is the set
/// of ARNs themselves, the spellings this regional endpoint reports a resource under
/// ([`super::selected_arns_in`]), rather than the identifiers the entries resolve to.
///
/// Steps 1 to 3 are [`admitted_arns`]'s, the very same admission
/// [`requested_identifiers`] applies — so a reader keyed by an ARN cannot refuse a list a
/// reader keyed by an identifier answers — and step 4 is the selection such a reader matches a
/// reported ARN by: an entry of another Region, of another partition or naming no account at
/// all can equal no ARN this endpoint reports, so it selects nothing rather than being refused.
/// What the reader states is only the member's name, the refusal sentence its surface words and
/// the account its ARN form names ([`admitted_arns`]'s `owning_account`).
pub fn requested_arns(
    member: &str,
    invalid_arn_message: &str,
    arns: Option<&[String]>,
    account_id: &str,
    region: &str,
    owning_account: &dyn Fn(&str) -> Option<String>,
) -> Result<Option<BTreeSet<String>>, String> {
    let Some(arns) = admitted_arns(member, invalid_arn_message, arns, account_id, owning_account)?
    else {
        return Ok(None);
    };
    Ok(selected_arns_in(Some(arns), region))
}

/// Steps 1 to 3 of the rule — the ADMISSION of a reader's ARN list, whatever the selection it
/// goes on to take over: the entries the list NAMES, every one of them admitted, or `None` when
/// it names none and so asks about the account's whole inventory.
///
/// `owning_account` is the member's own reading of one entry: the account its ARN names, or
/// `None` when the value is not an ARN of the resource the member documents — the ARN parser of
/// that member's surface, which is the only thing the three steps differ in besides the member's
/// name and the sentence `invalid_arn_message` that surface words a value it cannot read with.
pub fn admitted_arns<'a>(
    member: &str,
    invalid_arn_message: &str,
    arns: Option<&'a [String]>,
    account_id: &str,
    owning_account: &dyn Fn(&str) -> Option<String>,
) -> Result<Option<&'a [String]>, String> {
    let Some(arns) = named_identifiers(arns) else {
        return Ok(None);
    };
    if let Some(reason) = too_many_identifiers(member, arns.len()) {
        return Err(reason);
    }
    for arn in arns {
        let Some(named_account) = owning_account(arn) else {
            return Err(invalid_arn_message.to_string());
        };
        if arn_names_other_account(&named_account, account_id) {
            return Err(CROSS_ACCOUNT_MESSAGE.to_string());
        }
    }
    Ok(Some(arns))
}
