// SPDX-License-Identifier: CC0-1.0

//! What a REPORT ARN and a REPORT GROUP ARN a request hands over may be.
//!
//! Every member that addresses a report or a report group is typed `NonEmptyString`
//! (`BatchGetReportsInput$reportArns`, `BatchGetReportGroupsInput$reportGroupArns`,
//! `DescribeTestCasesInput$reportArn`), so the constraint walk admits any non-empty text and
//! the FORM question belongs to the service: a value that is not an ARN of the resource kind
//! the member addresses identifies no such resource in any account or Region, so there is
//! nothing to look up and the request is refused with the modelled `InvalidInputException`
//! before any lookup — rather than answered as a resource that merely is not held, which a
//! caller could not tell from a malformed value.
//!
//! A report ARN carries TWO parts (`report/<reportGroupName>:<reportId>`), and they are
//! judged separately: the ARN itself has to be one, and the report id behind it has to be a
//! report id — the UUID every report run this service mints is identified by
//! ([`super::report_uuid`]). An ARN whose id is not one names a report CodeBuild could never
//! have produced.

use super::{is_uuid, report_group_name_from_arn, report_ids_from_arn};

/// What CodeBuild states as the reason the report id inside a report ARN is not a report id,
/// carried by the modelled `InvalidInputException`.
///
/// Fixed text, under [`super::INVALID_REPORT_ARN_MESSAGE`]'s rule: it names the part of the
/// value at fault and the FORM that part has, and quotes neither the rejected id nor the
/// member that carried it, so every such value is refused with the same words. Recorded
/// behaviour — the model states no message for the error.
pub const INVALID_REPORT_ID_MESSAGE: &str = "Invalid report ID: Report ID should be in UUID format";

/// Why `value` cannot address a report run, as the message the modelled
/// `InvalidInputException` carries — or `None` when it can.
///
/// The two questions are asked in the order the value is read: a value that is no report ARN
/// of this service at all ([`report_ids_from_arn`]) is refused as such, and only then is the
/// report ID it carries judged — it has to be the UUID a report run of this service is
/// identified by ([`super::report_uuid`], which derives one for every run a build produces).
///
/// The SYNTAX question only, which is what keeps the two absent-input classes apart: a
/// well-formed report ARN this account holds no run under stays the store's answer — an entry
/// in the not-found half of a batch read, or the modelled missing resource on an operation
/// that acts on one report — while a value that addresses no report at all is refused.
pub fn report_arn_violation(value: &str) -> Option<String> {
    let Some((_, report_id)) = report_ids_from_arn(value) else {
        return Some(super::INVALID_REPORT_ARN_MESSAGE.to_string());
    };
    (!is_uuid(report_id)).then(|| INVALID_REPORT_ID_MESSAGE.to_string())
}

/// Why `value` cannot address a report group, as the message the modelled
/// `InvalidInputException` carries — or `None` when it can.
///
/// [`report_arn_violation`]'s rule for the other resource the report operations address by
/// ARN alone: a report group is addressed by its ARN and by nothing else — "the ARNs that
/// identify the report groups to return" — so a value that is not a report group ARN of this
/// service ([`report_group_name_from_arn`]) identifies no report group, and the name inside
/// the ARN is not judged further: `ReportGroupName` constrains only its length, so any
/// non-empty resource name can be one a report group was created under.
pub fn report_group_arn_violation(value: &str) -> Option<String> {
    report_group_name_from_arn(value)
        .is_none()
        .then(|| super::INVALID_REPORT_GROUP_ARN_MESSAGE.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Region the rows below are written for.
    const REGION: &str = "us-west-2";

    /// RULE: a value addresses a report run only when it is a report ARN of this service
    /// whose report id is the UUID a run is identified by; a value that is no report ARN is
    /// refused as such, and a report ARN carrying anything else as its id is refused for the
    /// id.
    ///
    /// The rows span both halves of the rule: the forms a value can fail to be a report ARN
    /// in, the forms an id can fail to be a UUID in, and — the accepted side — a UUID this
    /// service really mints, under a group name carrying a colon of its own.
    #[test]
    fn a_report_arn_is_judged_as_an_arn_and_then_as_a_report_id() {
        let minted = super::super::report_uuid("proj:0001", "group", 0, 1_700_000_000_000);
        let accepted = [
            ("a minted report id", super::super::report_arn(REGION, "group", &minted)),
            (
                "a lower-case uuid",
                super::super::report_arn(REGION, "group", "3f3ec2b3-57b1-4a16-9a6a-4a4d2b9c9a11"),
            ),
            (
                "an upper-case uuid",
                super::super::report_arn(REGION, "group", "3F3EC2B3-57B1-4A16-9A6A-4A4D2B9C9A11"),
            ),
            (
                "a group name carrying a colon",
                super::super::report_arn(REGION, "suite:coverage", &minted),
            ),
        ];
        for (case, arn) in accepted {
            assert_eq!(
                report_arn_violation(&arn),
                None,
                "case {case:?}: expected {arn} to address a report, got {:?}",
                report_arn_violation(&arn)
            );
        }

        let not_an_arn = [
            ("a bare group name", "group".to_string()),
            ("a group and id, unqualified", format!("group:{minted}")),
            (
                "the report group's own ARN",
                super::super::report_group_arn(REGION, "group"),
            ),
            (
                "a build ARN of this service",
                super::super::build_arn(REGION, &format!("group:{minted}")),
            ),
            ("the empty value", String::new()),
        ];
        for (case, value) in not_an_arn {
            assert_eq!(
                report_arn_violation(&value).as_deref(),
                Some(super::super::INVALID_REPORT_ARN_MESSAGE),
                "case {case:?}: expected the report-ARN sentence, got {:?}",
                report_arn_violation(&value)
            );
        }

        // Every way the id behind a well-formed report ARN can fail to be a UUID: a short
        // token, a word, a uuid missing or gaining a group, one with a non-hex digit, and one
        // whose groups are the wrong length.
        for id in [
            "0abc1234",
            "no-such-run",
            "3f3ec2b3-57b1-4a16-9a6a",
            "3f3ec2b3-57b1-4a16-9a6a-4a4d2b9c9a11-0000",
            "3f3ec2b3-57b1-4a16-9a6a-4a4d2b9c9axx",
            "3f3ec2b-357b1-4a16-9a6a-4a4d2b9c9a11",
        ] {
            let arn = super::super::report_arn(REGION, "group", id);
            assert_eq!(
                report_arn_violation(&arn).as_deref(),
                Some(INVALID_REPORT_ID_MESSAGE),
                "case {id:?}: expected the report-id sentence, got {:?}",
                report_arn_violation(&arn)
            );
        }
    }

    /// RULE: a value addresses a report group only when it is a report group ARN of this
    /// service, whatever name that ARN carries.
    #[test]
    fn a_report_group_is_addressed_by_its_own_arn_alone() {
        for name in ["group", "suite:coverage", "a", "Group_9-x"] {
            let arn = super::super::report_group_arn(REGION, name);
            assert_eq!(
                report_group_arn_violation(&arn),
                None,
                "case {name:?}: expected {arn} to address a report group, got {:?}",
                report_group_arn_violation(&arn)
            );
        }
        let refused = [
            ("a bare name", "group".to_string()),
            ("the empty value", String::new()),
            (
                "a report ARN of this service",
                super::super::report_arn(REGION, "group", "3f3ec2b3-57b1-4a16-9a6a-4a4d2b9c9a11"),
            ),
            (
                "a project ARN of this service",
                super::super::project_arn(REGION, "group"),
            ),
            (
                "another service's ARN",
                format!("arn:aws:codepipeline:{REGION}:000000000000:report-group/group"),
            ),
            (
                "a report group resource with no name",
                super::super::report_group_arn(REGION, ""),
            ),
        ];
        for (case, value) in refused {
            assert_eq!(
                report_group_arn_violation(&value).as_deref(),
                Some(super::super::INVALID_REPORT_GROUP_ARN_MESSAGE),
                "case {case:?}: expected the report-group-ARN sentence, got {:?}",
                report_group_arn_violation(&value)
            );
        }
    }
}
