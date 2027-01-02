// SPDX-License-Identifier: CC0-1.0

//! What a request-validation clause states when the value at fault sits at a member of a
//! STRUCTURE held in an ELEMENT of a collection, driven end to end over this service's
//! awsQuery HTTP surface with the shared harness in `crate::harness`.
//!
//! RULE: a requirement broken there is stated as its OWN clause, naming the full path the
//! framework's walk reports it at (`<member>.<1-based element index>.member.<struct
//! member>`), so a refusal carries one clause per offending ELEMENT and the envelope counts
//! them all; the clauses are stated in the order the request carried those elements, because
//! every finding about one member of the input is held under that member and stated in the
//! order the walk reached it:
//!
//! ```text
//! <N> validation errors detected: Value '<value>' at '<member>.1.member.<struct member>'
//! failed to satisfy constraint: <requirement>; Value '<value>' at '<member>.2.member.<struct
//! member>' …
//! ```
//!
//! This is the other half of `list_element_constraint_clauses.rs`, which pins what a clause
//! states when the ELEMENT ITSELF is the offending value (one collapsed clause at the
//! collection member, the element shape's whole requirement set bracketed): a structure's
//! member is reported at its own path, so it is neither collapsed onto the collection member
//! nor folded into one clause with the other elements.
//!
//! The envelope wording is stated through `crate::request_refusals::envelope` and the clauses
//! through `crate::validation_clause_order`, so this suite keeps no second copy of either.

use crate::harness::Emulator;
use crate::request_refusals::envelope;
use crate::validation_clause_order::{over_maximum, under_minimum};

/// The modelled bounds of `ConfigurationOptionSetting$ResourceName`
/// (`smithy_query(query="shape", shape="ConfigurationOptionSetting")`: `ResourceName`
/// `@length` min 1 max 256).
const RESOURCE_NAME_MAX: usize = 256;
/// See [`RESOURCE_NAME_MAX`].
const RESOURCE_NAME_MIN: usize = 1;

/// The modelled bounds of `Tag$Key` (`smithy_query(query="shape", shape="Tag")`: `Key`
/// targets `TagKey`, `@length` min 1 max 128).
const TAG_KEY_MAX: usize = 128;

/// An ARN of this service that `UpdateTagsForResource` names a resource with: the refusal
/// this suite asserts is a statement about the SHAPE of the request, raised before anything is
/// looked up, so the ARN only has to be a well-formed value.
const RESOURCE_ARN: &str = "arn:aws:elasticbeanstalk:us-west-2:000000000000:application/clause-app";

/// A `ResourceName` of `length` characters, distinguishable per element so a clause can be
/// attributed to the element it names.
fn resource_name(marker: char, length: usize) -> String {
    marker.to_string().repeat(length)
}

/// One request whose list carries elements with a faulty structure member, and the clauses the
/// refusal must state for it, in order.
struct Case {
    case: &'static str,
    action: &'static str,
    params: Vec<(String, String)>,
    clauses: Vec<String>,
}

/// The rows span what the rule generalises over: how many elements of one list are at fault
/// (one, two, four), WHERE they sit in the list (the head, the tail, either side of a
/// satisfying element), which structure member carries the fault (`resourceName`, a tag's
/// `key`), which bound it breaks (the length ceiling, the length floor), which element shape
/// holds the member (`ConfigurationOptionSetting`, `Tag`) and which operation was called.
fn cases() -> Vec<Case> {
    /// One option setting of a request: the parameters it contributes, with a `ResourceName`
    /// of the caller's choosing beside a well-formed namespace and option name.
    fn option_setting(index: usize, resource_name: &str) -> Vec<(String, String)> {
        vec![
            (
                format!("OptionSettings.member.{index}.Namespace"),
                "aws:autoscaling:asg".to_string(),
            ),
            (
                format!("OptionSettings.member.{index}.OptionName"),
                "MinSize".to_string(),
            ),
            (
                format!("OptionSettings.member.{index}.ResourceName"),
                resource_name.to_string(),
            ),
        ]
    }

    /// The parameters of a request carrying `settings` option settings, in order.
    fn option_settings(settings: &[&str]) -> Vec<(String, String)> {
        settings
            .iter()
            .enumerate()
            .flat_map(|(position, name)| option_setting(position + 1, name))
            .collect()
    }

    /// The member path a clause about the option setting at `index` names.
    fn option_resource_path(index: usize) -> String {
        format!("optionSettings.{index}.member.resourceName")
    }

    let four: Vec<String> = ['a', 'b', 'c', 'd']
        .into_iter()
        .map(|marker| resource_name(marker, RESOURCE_NAME_MAX + 1))
        .collect();
    let long = resource_name('x', RESOURCE_NAME_MAX + 1);
    let longer = resource_name('y', RESOURCE_NAME_MAX + 9);
    let admitted = resource_name('o', RESOURCE_NAME_MAX);
    let long_key = "k".repeat(TAG_KEY_MAX + 1);

    vec![
        Case {
            case: "four option settings, every one of them past the resource-name ceiling",
            action: "CreateConfigurationTemplate",
            params: {
                let mut params = vec![
                    ("ApplicationName".to_string(), "clause-app".to_string()),
                    ("TemplateName".to_string(), "clause-template".to_string()),
                ];
                params.extend(option_settings(
                    &four.iter().map(String::as_str).collect::<Vec<&str>>(),
                ));
                params
            },
            clauses: four
                .iter()
                .enumerate()
                .map(|(position, value)| {
                    over_maximum(
                        value,
                        &option_resource_path(position + 1),
                        RESOURCE_NAME_MAX,
                    )
                })
                .collect(),
        },
        Case {
            case: "one option setting at fault, at the tail of a list whose others are admitted",
            action: "CreateConfigurationTemplate",
            params: {
                let mut params = vec![
                    ("ApplicationName".to_string(), "clause-app".to_string()),
                    ("TemplateName".to_string(), "clause-template".to_string()),
                ];
                params.extend(option_settings(&[admitted.as_str(), long.as_str()]));
                params
            },
            clauses: vec![over_maximum(
                &long,
                &option_resource_path(2),
                RESOURCE_NAME_MAX,
            )],
        },
        Case {
            case: "two option settings at fault with an admitted one between them, on an update",
            action: "UpdateEnvironment",
            params: {
                let mut params = vec![("EnvironmentName".to_string(), "clause-env".to_string())];
                params.extend(option_settings(&[
                    longer.as_str(),
                    admitted.as_str(),
                    long.as_str(),
                ]));
                params
            },
            clauses: vec![
                over_maximum(&longer, &option_resource_path(1), RESOURCE_NAME_MAX),
                over_maximum(&long, &option_resource_path(3), RESOURCE_NAME_MAX),
            ],
        },
        Case {
            case: "an option setting whose resource name is under the floor",
            action: "CreateConfigurationTemplate",
            params: {
                let mut params = vec![
                    ("ApplicationName".to_string(), "clause-app".to_string()),
                    ("TemplateName".to_string(), "clause-template".to_string()),
                ];
                params.extend(option_settings(&[admitted.as_str(), ""]));
                params
            },
            clauses: vec![under_minimum(
                "",
                &option_resource_path(2),
                RESOURCE_NAME_MIN,
            )],
        },
        Case {
            case: "two tags whose keys are past the tag-key ceiling",
            action: "UpdateTagsForResource",
            params: vec![
                ("ResourceArn".to_string(), RESOURCE_ARN.to_string()),
                ("TagsToAdd.member.1.Key".to_string(), long_key.clone()),
                (
                    "TagsToAdd.member.1.Value".to_string(),
                    "clause".to_string(),
                ),
                ("TagsToAdd.member.2.Key".to_string(), long_key.clone()),
                (
                    "TagsToAdd.member.2.Value".to_string(),
                    "clause".to_string(),
                ),
            ],
            clauses: vec![
                over_maximum(&long_key, "tagsToAdd.1.member.key", TAG_KEY_MAX),
                over_maximum(&long_key, "tagsToAdd.2.member.key", TAG_KEY_MAX),
            ],
        },
    ]
}

/// RULE, over the rows above.
#[tokio::test]
async fn a_structure_member_in_a_list_element_earns_its_own_clause_in_request_order() {
    let emulator = Emulator::new();

    for Case {
        case,
        action,
        params,
        clauses,
    } in cases()
    {
        let borrowed: Vec<(&str, &str)> = params
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        let refused = emulator.call(action, &borrowed).await;
        assert_eq!(
            (refused.status, refused.error_code()),
            (400, "ValidationError"),
            "case {case:?}: expected HTTP 400 ValidationError, got {} and body {}",
            refused.status,
            refused.body
        );
        let expected = format!("{}{}", envelope(clauses.len()), clauses.join("; "));
        assert_eq!(
            refused.error_message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            refused.error_message()
        );
    }
}

/// The other side of the same rule: a structure member every requirement of its shape admits
/// earns no request-validation refusal, so the clause above is never stated about a value the
/// member accepts.
///
/// The rows are the published bounds of `ResourceName` themselves — one character, the
/// modelled maximum of 256, and an ordinary value between them — beside the element positions
/// the rule above reports at.
#[tokio::test]
async fn a_structure_member_its_shape_admits_is_not_refused_as_malformed() {
    let emulator = Emulator::new();

    let shortest = resource_name('s', RESOURCE_NAME_MIN);
    let longest = resource_name('l', RESOURCE_NAME_MAX);
    let rows: [(&str, &str); 3] = [
        ("a resource name of one character, its modelled minimum", shortest.as_str()),
        ("a resource name of 256 characters, its modelled maximum", longest.as_str()),
        ("an ordinary resource name", "clause-resource"),
    ];

    for (case, value) in rows {
        let params: Vec<(&str, &str)> = vec![
            ("ApplicationName", "clause-app"),
            ("TemplateName", "clause-template"),
            ("OptionSettings.member.1.Namespace", "aws:autoscaling:asg"),
            ("OptionSettings.member.1.OptionName", "MinSize"),
            ("OptionSettings.member.1.ResourceName", value),
        ];
        let answered = emulator.call("CreateConfigurationTemplate", &params).await;
        assert_ne!(
            answered.error_code(),
            "ValidationError",
            "case {case:?}: a resource name the member's shape admits must not be refused as \
             malformed, got {} and body {}",
            answered.status,
            answered.body
        );
    }
}
