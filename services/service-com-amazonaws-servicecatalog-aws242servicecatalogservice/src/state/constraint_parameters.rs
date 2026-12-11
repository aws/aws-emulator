// SPDX-License-Identifier: CC0-1.0

//! What a constraint's `Parameters` document has to SAY for Service Catalog to act on it: the
//! validation `CreateConstraint` and `UpdateConstraint` hold one to, in its own file because
//! the rule belongs to the parameter document rather than to either call.
//!
//! `CreateConstraint$Parameters` is "the constraint parameters, in JSON format. The syntax
//! depends on the constraint type", and for a `STACKSET` constraint that syntax is
//! `{"Version": "String", "Properties": {"AccountList": [ "String" ], "RegionList": [ "String"
//! ], "AdminRole": "String", "ExecutionRole": "String"}}`. Its `AccountList` names the accounts
//! "Products with a STACKSET constraint" launch their stack set into, and an account is named
//! by its ID — decimal digits, the shape of every AWS account id (this model's own `AccountId`,
//! `@pattern("^[0-9]{12}$")`, the shape `ConstraintDetail$Owner` targets). The ONE exception is
//! the list that names the account the catalogue itself lives in: Service Catalog names that
//! account with its own `self` keyword (the value `AccessLevelFilter$Value` documents as "the
//! user to which the access level applies"), and a list carrying it is the whole list — the
//! keyword stands for one account, so it cannot be mixed with ids.
//!
//! An entry outside that — the keyword beside an account id, a name, digits with separators —
//! names no account the stack set could be launched into, so it is refused with this
//! operation's own parameter error rather than stored.

/// The `ConstraintType` whose parameters name the accounts, Regions and roles a product's
/// stack set is launched into (`ConstraintType`'s own `STACKSET`).
pub const CONSTRAINT_TYPE_STACKSET: &str = "STACKSET";

/// The member a versioned parameter document carries its own values under, and the member of
/// a stack-set constraint's that names the accounts.
pub(super) const PROPERTIES_MEMBER: &str = "Properties";
const ACCOUNT_LIST_MEMBER: &str = "AccountList";

/// The keyword that names the account the catalogue itself lives in, which an account list
/// carries INSTEAD OF any id — this service's own `self`
/// ([`super::ACCESS_LEVEL_FILTER_SELF`], the value `AccessLevelFilter$Value` documents).
const OWN_ACCOUNT_KEYWORD: &str = super::ACCESS_LEVEL_FILTER_SELF;

/// Why `parameters` is a document Service Catalog will not act on for a constraint of
/// `constraint_type`, or `None` when it is one that service will.
///
/// The document itself must be a JSON OBJECT for every type — "the constraint parameters, in
/// JSON format" — and a `STACKSET` constraint's `AccountList` must name accounts the stack set
/// could be launched into ([`invalid_account_list_entry`]). Every other rule a constraint type
/// has is about values only the services behind them can resolve (the role a launch assumes,
/// the topics a notification reaches, the rules a template is checked against), so nothing else
/// is judged here.
///
/// An account list with NO entries is left to that service as well: nothing recorded says what
/// Service Catalog answers for one, so an empty list is not refused here rather than refused on
/// a rule this emulator would have invented for it.
pub fn constraint_parameters_violation(
    constraint_type: &str,
    parameters: &str,
) -> Option<String> {
    let document = match serde_json::from_str::<serde_json::Value>(parameters) {
        Ok(serde_json::Value::Object(document)) => document,
        // "The constraint parameters, in JSON format": a value that is not a JSON object is a
        // parameter this operation cannot act on, whatever the constraint type.
        _ => {
            return Some(
                "Package properties validation failed: Could not read package properties from \
                 JSON."
                    .to_string(),
            )
        }
    };
    if constraint_type != CONSTRAINT_TYPE_STACKSET {
        return None;
    }
    let accounts = document
        .get(PROPERTIES_MEMBER)
        .and_then(|properties| properties.get(ACCOUNT_LIST_MEMBER));
    let Some(serde_json::Value::Array(accounts)) = accounts else {
        return None;
    };
    // The keyword stands for the ONE account the catalogue lives in, so the list that carries
    // it is the whole list; every other list names its accounts by id.
    if names_the_catalogue_account(accounts) {
        return None;
    }
    accounts.iter().find_map(invalid_account_list_entry)
}

/// Whether `accounts` is the list that names the account the catalogue itself lives in: the
/// `self` keyword, alone.
fn names_the_catalogue_account(accounts: &[serde_json::Value]) -> bool {
    accounts.len() == 1 && accounts[0].as_str() == Some(OWN_ACCOUNT_KEYWORD)
}

/// The sentence one `AccountList` entry that names no account is refused with, or `None` for
/// an entry that names one.
///
/// The whole sentence is Service Catalog's own, read off the recorded refusal of an
/// `AWS::ServiceCatalog::StackSetConstraint` whose declared account list that service rejects
/// (in the behavioral corpus `simparity-behavioral-aws-v1`, check
/// `cloudformation__servicecatalog.deploy-servicecatalog-stackset-constraint-account-list-\
/// rejected`, whose handler reason quotes it in full before that service's SDK diagnostic):
/// both clauses are fixed text, and the only variable part is the entry the request carried.
///
/// The rule the sentence states is the rule applied: the form an account id has is decimal
/// digits and nothing else, the `self` keyword having already been admitted for the list that
/// is exactly it ([`names_the_catalogue_account`]).
fn invalid_account_list_entry(account: &serde_json::Value) -> Option<String> {
    let entry = match account {
        serde_json::Value::String(entry) => entry.clone(),
        // A number or any other JSON scalar is not the string that member takes, and reporting
        // it as written is what says which entry was refused.
        other => other.to_string(),
    };
    if !entry.is_empty() && entry.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(format!(
        "Account '{entry}' should only contain numbers, unless {ACCOUNT_LIST_MEMBER} is exactly \
         [\"{OWN_ACCOUNT_KEYWORD}\"]."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `STACKSET` constraint's `AccountList` names its accounts by ID, except for the one
    /// list that names the account the catalogue lives in — this service's `self` keyword,
    /// alone. The rows differ along what an entry is and how many entries the list carries.
    #[test]
    fn stackset_account_list_entries_must_name_an_account() {
        let own = ::emulator_server::emulator_account_id();
        let cases: &[(&str, serde_json::Value, bool)] = &[
            (
                "the keyword for this catalogue's own account, alone",
                serde_json::json!([OWN_ACCOUNT_KEYWORD]),
                true,
            ),
            ("that account's own id", serde_json::json!([own]), true),
            (
                "two accounts named by id",
                serde_json::json!(["123456789012", "210987654321"]),
                true,
            ),
            (
                "the keyword beside an account id",
                serde_json::json!([OWN_ACCOUNT_KEYWORD, own]),
                false,
            ),
            (
                "the keyword twice",
                serde_json::json!([OWN_ACCOUNT_KEYWORD, OWN_ACCOUNT_KEYWORD]),
                false,
            ),
            ("a name", serde_json::json!(["my-account"]), false),
            (
                "digits with a separator",
                serde_json::json!(["1234-5678-9012"]),
                false,
            ),
            (
                "the keyword in another case",
                serde_json::json!(["SELF"]),
                false,
            ),
            ("an empty entry", serde_json::json!([""]), false),
            (
                "one account named by id beside a name",
                serde_json::json!([own, "my-account"]),
                false,
            ),
        ];
        for (case, accounts, accepted) in cases {
            let parameters = serde_json::json!({
                "Version": "2.0",
                "Properties": { "AccountList": accounts, "RegionList": ["us-east-1"] },
            })
            .to_string();
            let violation =
                constraint_parameters_violation(CONSTRAINT_TYPE_STACKSET, &parameters);
            assert_eq!(
                violation.is_none(),
                *accepted,
                "case {case:?}: expected accepted={accepted}, got {violation:?}"
            );
            if !*accepted {
                let violation = violation.unwrap_or_default();
                assert!(
                    violation.contains(ACCOUNT_LIST_MEMBER),
                    "case {case:?}: expected the refusal to name {ACCOUNT_LIST_MEMBER}, got \
                     {violation:?}"
                );
            }
        }
    }

    /// The account-list rule is the STACKSET constraint's alone: no other constraint type's
    /// parameters carry an account list, so a document that would fail that rule under
    /// `STACKSET` is accepted under every other type.
    #[test]
    fn only_a_stackset_constraint_is_held_to_the_account_list() {
        let parameters = serde_json::json!({
            "Properties": { "AccountList": ["not-an-account"] },
        })
        .to_string();
        for constraint_type in ["LAUNCH", "NOTIFICATION", "RESOURCE_UPDATE", "TEMPLATE"] {
            let violation = constraint_parameters_violation(constraint_type, &parameters);
            assert!(
                violation.is_none(),
                "case {constraint_type:?}: expected no violation, got {violation:?}"
            );
        }
    }

    /// "The constraint parameters, in JSON format": a value that is not a JSON object is
    /// refused for every constraint type.
    #[test]
    fn parameters_must_be_a_json_object() {
        let cases: &[(&str, &str)] = &[
            ("a bare word", "not json"),
            ("a JSON array", "[]"),
            ("a JSON string", "\"text\""),
            ("nothing at all", ""),
        ];
        for (case, parameters) in cases {
            for constraint_type in [CONSTRAINT_TYPE_STACKSET, "LAUNCH"] {
                let violation = constraint_parameters_violation(constraint_type, parameters);
                assert!(
                    violation.is_some(),
                    "case {case:?} as {constraint_type}: expected a violation, got none"
                );
            }
        }
    }
}
