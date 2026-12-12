// SPDX-License-Identifier: CC0-1.0

//! How a request ADDRESSES an Auto Scaling group: by the group's name, or by its Amazon
//! Resource Name.
//!
//! # The rule
//!
//! Two of this service's members admit either form — the `AutoScalingGroupName` of the two
//! lifecycle callbacks, which the model targets at `ResourceName`
//! (`smithy_query(query="shape",shape="ResourceName")`: `@length(min:1,max:1600)`) rather
//! than at the `XmlStringMaxLen255` every other operation's group-name member targets. That
//! shape is the one the model documents on every member taking "the name or Amazon Resource
//! Name (ARN) of" a resource
//! (`smithy_query(query="doc",shape="DeletePolicyType",member="PolicyName")`), and its wider
//! bound is what admits an ARN beside a name.
//!
//! Reading that reference is part of ADMITTING the request, so it happens before any state is
//! resolved: a value that can only be an ARN — one written in the ARN form, or one longer than
//! a group NAME may be — and is not a well-formed Auto Scaling group ARN names nothing, which
//! is a fault in the REQUEST rather than a resource that happens to be absent. The two are
//! client-visible as different things — a malformed request is permanent and caller-side,
//! while "no active lifecycle action" is a transient, state-dependent condition a caller polls
//! on — so they are answered under different error codes.
//!
//! How long a group NAME may be is the model's own: the `XmlStringMaxLen255` every OTHER
//! operation's `AutoScalingGroupName` targets
//! (`smithy_query(query="shape",shape="XmlStringMaxLen255")`: `@length(min:1,max:255)`), so a
//! value longer than that can only have been meant as the other form the member admits.
//!
//! A shorter value that is not written in the ARN form is a group name, whatever it holds: the
//! ARN form is what says such a value was meant as an ARN, exactly as it is for the policy a
//! scaling request names by "the name or ARN of the policy" ([`super::policy_execution`]).
//!
//! The ARN itself is read through this repository's one caller-supplied-ARN parse
//! ([`::service_common::arn`]), so a value that is ARN-shaped but carries too few fields,
//! names another vendor or names another resource type is read here exactly as every other
//! service reads such a value.

/// The ARN namespace of an Auto Scaling group: the vendor field of the ARNs this service mints
/// for one ([`super::group_arn`]).
const GROUP_ARN_VENDOR: &str = "autoscaling";

/// The resource TYPE an Auto Scaling group's ARN names, and the token that introduces the
/// group's own name inside that ARN's resource field.
///
/// Both are read off the form this service REPORTS a group's ARN in ([`super::group_arn`]), so
/// a reference this module resolves is exactly a value the service itself hands out.
const GROUP_RESOURCE_TYPE: &str = "autoScalingGroup";
const GROUP_NAME_QUALIFIER: &str = "autoScalingGroupName/";

/// What this service answers a value on a name-or-ARN member that it could only read as an
/// ARN and could not read as one of the resource the member takes: fixed text, naming neither
/// the member nor the value.
pub const INVALID_ARN_MESSAGE: &str = "Invalid ARN specified";

/// The longest an Auto Scaling group's NAME is: the `@length` maximum of the
/// `XmlStringMaxLen255` every other operation's `AutoScalingGroupName` targets
/// (`smithy_query(query="shape",shape="XmlStringMaxLen255")`).
pub const MAX_GROUP_NAME: usize = 255;

/// The group the reference `value` addresses — the value itself when it is a group NAME, and
/// the name inside it when it is a well-formed Auto Scaling group ARN — or `Err` for a value
/// that can only be an ARN and names no group ([`INVALID_ARN_MESSAGE`]).
///
/// Whether the account answers to the name this hands back is a question about STATE, which
/// the caller asks afterwards.
pub fn addressed_group(value: &str) -> Result<&str, &'static str> {
    let only_an_arn = value.starts_with(::service_common::arn::ARN_PREFIX)
        || value.chars().count() > MAX_GROUP_NAME;
    if !only_an_arn {
        return Ok(value);
    }
    group_named_by_arn(value).ok_or(INVALID_ARN_MESSAGE)
}

/// The group name the Auto Scaling group ARN `value` names, or `None` for a value that is not
/// one: it has to be a well-formed resource ARN of this service's own namespace, naming a
/// group, and qualified by a non-empty group name.
fn group_named_by_arn(value: &str) -> Option<&str> {
    let arn = ::service_common::arn::parse_of(value, GROUP_ARN_VENDOR)?;
    let qualified = arn
        .resource
        .strip_prefix(GROUP_RESOURCE_TYPE)?
        .strip_prefix(':')?;
    let name = qualified
        .split_once(GROUP_NAME_QUALIFIER)
        .map(|(_, name)| name)?;
    (!name.is_empty()).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::{addressed_group, INVALID_ARN_MESSAGE, MAX_GROUP_NAME};

    /// RULE: a reference is read as a group NAME unless it can only be an ARN — written in the
    /// ARN form, or longer than a group name may be — and a value that can only be an ARN and
    /// names no Auto Scaling group addresses nothing.
    ///
    /// The rows span what a reference can be: plain names at each end of what a NAME may be,
    /// including ones holding the characters an ARN is written with, the ARN form this service
    /// itself reports, and each way a value that can only be an ARN fails to name a group.
    #[test]
    fn a_reference_names_a_group_or_is_no_arn_at_all() {
        let account = ::engine::emulator_account_id();
        let group_arn = super::super::group_arn(
            "us-west-2",
            "11111111-0000-4000-8000-000000000001",
            "asg-read",
        );
        // (case, the reference, the group it addresses — `Err` for one that addresses nothing)
        let rows: Vec<(&str, String, Result<String, &str>)> = vec![
            (
                "a plain name",
                "asg-read".to_string(),
                Ok("asg-read".to_string()),
            ),
            ("the shortest name", "a".to_string(), Ok("a".to_string())),
            (
                "a name at the longest a group name may be",
                "g".repeat(MAX_GROUP_NAME),
                Ok("g".repeat(MAX_GROUP_NAME)),
            ),
            (
                "a name holding colons, which opens no ARN",
                "asg:read:1".to_string(),
                Ok("asg:read:1".to_string()),
            ),
            (
                "a name merely beginning with the letters of the prefix",
                "arnold".to_string(),
                Ok("arnold".to_string()),
            ),
            (
                "the ARN this service reports for a group",
                group_arn.clone(),
                Ok("asg-read".to_string()),
            ),
            (
                "that ARN in another partition",
                format!(
                    "arn:aws-us-gov:autoscaling:us-gov-west-1:{account}:autoScalingGroup:1:\
                     autoScalingGroupName/asg-read"
                ),
                Ok("asg-read".to_string()),
            ),
            (
                "a group name with slashes, which the qualifier does not end",
                format!(
                    "arn:aws:autoscaling:us-west-2:{account}:autoScalingGroup:1:\
                     autoScalingGroupName/asg/read"
                ),
                Ok("asg/read".to_string()),
            ),
            (
                "the ARN prefix alone",
                "arn:".to_string(),
                Err(INVALID_ARN_MESSAGE),
            ),
            (
                "too few fields",
                format!("arn:aws:autoscaling:us-west-2:{account}"),
                Err(INVALID_ARN_MESSAGE),
            ),
            (
                "no partition",
                format!(
                    "arn::autoscaling:us-west-2:{account}:autoScalingGroup:1:\
                     autoScalingGroupName/asg-read"
                ),
                Err(INVALID_ARN_MESSAGE),
            ),
            (
                "another vendor",
                format!(
                    "arn:aws:ec2:us-west-2:{account}:autoScalingGroup:1:\
                     autoScalingGroupName/asg-read"
                ),
                Err(INVALID_ARN_MESSAGE),
            ),
            (
                "another resource type",
                format!("arn:aws:autoscaling:us-west-2:{account}:scalingPolicy:1:policyName/p"),
                Err(INVALID_ARN_MESSAGE),
            ),
            (
                "a group ARN naming no group",
                format!("arn:aws:autoscaling:us-west-2:{account}:autoScalingGroup:1"),
                Err(INVALID_ARN_MESSAGE),
            ),
            (
                "a group ARN whose name is empty",
                format!(
                    "arn:aws:autoscaling:us-west-2:{account}:autoScalingGroup:1:\
                     autoScalingGroupName/"
                ),
                Err(INVALID_ARN_MESSAGE),
            ),
            (
                "one character past the longest a group name may be",
                "v".repeat(MAX_GROUP_NAME + 1),
                Err(INVALID_ARN_MESSAGE),
            ),
            (
                "a value at the longest the member admits",
                "v".repeat(1600),
                Err(INVALID_ARN_MESSAGE),
            ),
        ];
        for (case, reference, expected) in rows {
            let addressed = addressed_group(&reference).map(::std::string::ToString::to_string);
            assert_eq!(
                addressed, expected,
                "case {case:?}: expected the reference to address {expected:?}, got {addressed:?}"
            );
        }
    }
}
