// SPDX-License-Identifier: CC0-1.0

//! The MODEL VALIDATION this service runs at its FRONT DOOR, against the resource type's
//! CloudFormation registry schema.
//!
//! ## The rule this module implements
//!
//! A resource model a request carries — the `DesiredState` of a create, the model a patch
//! leaves behind on an update — is validated against the resource type's registry schema
//! BEFORE anything the request names is resolved, before any handler is asked and before a
//! resource operation request is minted. A model that is not a model of the type is therefore
//! a fault in the CALL: a property whose value is outside a constraint or the JSON type that
//! schema declares for it, a property the schema declares `required` that the model names no
//! value for, or a property the schema does not declare at all. It is refused synchronously,
//! with the model validator's own diagnostic naming the offending property — its JSON pointer
//! in the validated document for a value, the key itself for a presence — and what it failed
//! ([`failure`], [`required_failure`], [`extraneous_failure`]).
//!
//! That is a different plane from a handler's verdict about the input. A handler verdict is
//! reached asynchronously, after the request has been accepted, and is reported on the
//! request's own terminal event — so a caller has to poll for it. A model the type's schema
//! could never admit needs no handler to decide it, and a caller must not have to poll to
//! learn that the model it wrote is not a model of the type. Everything the schema does NOT
//! state — the owning service's own naming rules, the prefixes it keeps for itself, a quota,
//! a key policy — stays the handler's, where it is reached when the work falls due.
//!
//! ## What a row carries, and where it comes from
//!
//! [`TYPE_SCHEMAS`] is a catalogue: one row per resource type, carrying the properties whose
//! VALUE this stage judges — each with the JSON `type` the schema declares and the constraint
//! keywords it states for it ([`Constraint`]). Catalog source: the `properties` of each type's
//! resource provider schema, as CloudFormation publishes it (`DescribeType`). Where a schema
//! republishes a value set or a bound the OWNING service's own API publishes — a parameter's
//! tiers, a log group's retention catalogue, an alarm's evaluation periods — the row reads
//! that service's own published set rather than restating it, so the two cannot drift apart.
//!
//! WHICH properties that schema declares `required` is not stated here either: that list is
//! read from the workspace's own record of it
//! ([`::service_common::cfn_provisioning::declared_required_properties`]), the same record the
//! CloudFormation registry reports as the `required` of the type's schema — so a client reads
//! one required list off the registry and this stage judges its model by that same list. That
//! keyword is therefore answered for every type the record carries a list for, whether or not
//! the table above judges the VALUE of any property of it: the presence of a required property
//! needs nothing else of the schema to be known.
//!
//! WHICH properties a type declares at all is not stated here: that set belongs to the type's
//! provider, the module that reads a model of the type property by property, and is read from
//! there ([`super::native::declared_properties`]) — so one catalogue answers it for every
//! stage, and this one cannot refuse as undeclared a property that module reads.
//!
//! Three keywords of the schema are therefore answered here about the document's own root:
//!
//! * `type` and the constraint keywords, judged against the value a property carries;
//! * `required`, the properties a model of the type cannot be without;
//! * `additionalProperties`, which every resource provider schema states as `false` — so a
//!   property the type does not declare is one no model of it may carry.
//!
//! A schema may state a CHOICE at that same root beside those keywords — a `oneOf` or `anyOf`
//! between sets of properties, which is how a schema states that a model carries one of two
//! properties rather than anything about either on its own. Such a root is a COMPOSITION of the
//! schema's own keywords and each choice it states, and a model of the type satisfies it only by
//! satisfying every part: which choices a type states is read from the workspace's own record of
//! them ([`::service_common::cfn_provisioning::declared_root_compositions`]), the same record
//! the CloudFormation registry publishes as the type's `oneOf`/`anyOf`, and a model that fails
//! either part is reported as that composition ([`composed_root_failure`]).
//!
//! A schema states requirements at every level it DEFINES, so one more keyword is answered
//! BELOW that root: the `required` of the definition the items of a list-valued property are
//! of ([`item_definition_failure`]) — which members an object inside such a property cannot be
//! without. That list is not stated here either: it is read from the workspace's own record of
//! what a schema declares ([`::service_common::cfn_provisioning::declared_item_definition`]),
//! beside the root `required` the stage above reads from the same place.
//!
//! The catalogue is deliberately PARTIAL and fail-open, as every schema catalogue in this
//! crate is: a type with no row at all is left to the owning service's handler, which is the
//! authority on everything the schema does not state, and so is every value of a property no
//! row judges and every item of a property the record states no definition for.

use ::std::collections::BTreeMap;
use ::std::sync::OnceLock;

use ::serde_json::Value;
use ::service_common::cfn_provisioning::{CompositionKeyword, DeclaredComposition};
use ::service_com_amazonaws_cloudwatchlogs_logs_20140328::ops::types::LOG_GROUP_CLASS_VALUES;
use ::service_com_amazonaws_cloudwatchlogs_logs_20140328::state::RETENTION_IN_DAYS_VALUES;
use ::service_com_amazonaws_sfn_awsstepfunctions::ops::types::STATE_MACHINE_TYPE_VALUES;
use ::service_com_amazonaws_ssm_amazonssm::ops::types::PARAMETER_TIER_VALUES;
use ::service_com_amazonaws_ssm_amazonssm::state as ssm;

// The two types that ARE a queue's access policy, named through the PROVIDER that stands behind
// both, so the row this stage judges and the handler that reads a model of the type cannot name
// different types.
use super::native::{
    QUEUE_INLINE_POLICY_TYPE_NAME as QUEUE_INLINE_POLICY, QUEUE_POLICY_TYPE_NAME as QUEUE_POLICY,
};

/// The JSON type a property's schema declares under its `type` keyword, named as the model
/// validator's own diagnostic names it.
///
/// The one naming of that keyword in this crate: the stage below judges a SUBMITTED model's
/// values by it, and the read projection of a model an owning service answered
/// ([`super::stack_provisioned`]) carries each property in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::state) enum DeclaredType {
    /// `"type": "string"`.
    Text,
    /// `"type": "integer"` — a number with nothing after the decimal point.
    Integer,
    /// `"type": "number"`, which every integer is one of.
    Number,
    /// `"type": "boolean"`.
    Flag,
    /// `"type": "object"`.
    Structure,
    /// `"type": "array"`.
    Collection,
}

impl DeclaredType {
    /// The name the validator's diagnostic states this type under.
    fn name(self) -> &'static str {
        match self {
            Self::Text => "String",
            Self::Integer => "Integer",
            Self::Number => "Number",
            Self::Flag => "Boolean",
            Self::Structure => "JSONObject",
            Self::Collection => "JSONArray",
        }
    }

    /// Whether `value` is of this type. An integer satisfies `number`, as JSON Schema's own
    /// numeric types nest; nothing else nests.
    pub(in crate::state) fn admits(self, value: &Value) -> bool {
        match self {
            Self::Text => value.is_string(),
            Self::Integer => is_integer(value),
            Self::Number => value.is_number(),
            Self::Flag => value.is_boolean(),
            Self::Structure => value.is_object(),
            Self::Collection => value.is_array(),
        }
    }
}

/// Whether `value` is a number with nothing after the decimal point, which is what JSON
/// Schema's `integer` type admits.
fn is_integer(value: &Value) -> bool {
    value
        .as_f64()
        .is_some_and(|number| number.fract() == 0.0_f64)
}

/// The type name the validator's diagnostic reports for a value it FOUND, which is the JSON
/// type of the value itself.
fn found_type(value: &Value) -> &'static str {
    match value {
        Value::Null => "Null",
        Value::Bool(_) => DeclaredType::Flag.name(),
        Value::Number(_) if is_integer(value) => DeclaredType::Integer.name(),
        Value::Number(_) => DeclaredType::Number.name(),
        Value::String(_) => DeclaredType::Text.name(),
        Value::Array(_) => DeclaredType::Collection.name(),
        Value::Object(_) => DeclaredType::Structure.name(),
    }
}

/// One constraint keyword a property's schema states, and what it states.
///
/// A constraint judges only values of the type the property declares: the `type` keyword is
/// what judges the type itself, and the validator reports ONE failure per value.
#[derive(Debug, Clone, Copy)]
enum Constraint {
    /// `pattern`: the regular expression the whole value must match.
    Pattern(&'static str),
    /// `enum`, over the strings the schema publishes.
    AdmittedText(&'static [&'static str]),
    /// `enum`, over the integers the schema publishes.
    AdmittedIntegers(&'static [i32]),
    /// `minLength`: the fewest characters the value may carry.
    MinLength(usize),
    /// `maxLength`: the most characters the value may carry.
    MaxLength(usize),
    /// `minimum`: the smallest number the value may be.
    Minimum(f64),
}

impl Constraint {
    /// The schema keyword this constraint is stated under, which is the keyword a failure
    /// naming it reports.
    fn keyword(self) -> &'static str {
        match self {
            Self::Pattern(_) => "pattern",
            Self::AdmittedText(_) | Self::AdmittedIntegers(_) => "enum",
            Self::MinLength(_) => "minLength",
            Self::MaxLength(_) => "maxLength",
            Self::Minimum(_) => "minimum",
        }
    }

    /// Whether `value` satisfies this constraint — true for a value of another JSON type,
    /// which the `type` keyword is what judges.
    fn admits(self, value: &Value) -> bool {
        match self {
            Self::Pattern(pattern) => value
                .as_str()
                .is_none_or(|text| matches_pattern(pattern, text)),
            Self::AdmittedText(admitted) => {
                value.as_str().is_none_or(|text| admitted.contains(&text))
            }
            Self::AdmittedIntegers(admitted) => value.as_i64().is_none_or(|number| {
                i32::try_from(number).is_ok_and(|number| admitted.contains(&number))
            }),
            Self::MinLength(fewest) => value
                .as_str()
                .is_none_or(|text| text.chars().count() >= fewest),
            Self::MaxLength(most) => value
                .as_str()
                .is_none_or(|text| text.chars().count() <= most),
            Self::Minimum(smallest) => value.as_f64().is_none_or(|number| number >= smallest),
        }
    }
}

/// One property of a resource type's schema whose value that schema constrains.
#[derive(Debug, Clone, Copy)]
struct PropertySchema {
    /// The property, as the type's schema names it — which is the name a resource model
    /// carries it under.
    property: &'static str,
    /// The JSON type the schema declares for it (`type`).
    declared: DeclaredType,
    /// The constraint keywords the schema states for it, in the order a failure is looked
    /// for: the first one the value fails is the one reported.
    constraints: &'static [Constraint],
}

impl PropertySchema {
    /// The diagnostic for `value` at this property, or `None` where the schema admits it.
    ///
    /// The declared TYPE is judged first, because a constraint over a value of another type
    /// states nothing about it. A property whose schema publishes a value SET is judged as the
    /// COMPOSITION it is ([`COMPOSED_SUBSCHEMAS`]), so a value that satisfies neither the type
    /// nor the set is reported as matching neither subschema, with the failure of each one.
    fn failure(&self, value: &Value) -> Option<String> {
        let enumerated = self
            .constraints
            .iter()
            .any(|constraint| constraint.keyword() == ENUM_KEYWORD);
        if !self.declared.admits(value) {
            let found = found_type(value);
            return Some(if enumerated {
                composition_failure(
                    self.property,
                    0,
                    &[
                        type_clause(self.property, self.declared.name(), found),
                        keyword_clause(self.property, ENUM_KEYWORD),
                    ],
                )
            } else {
                type_failure(self.property, self.declared.name(), found)
            });
        }
        let violated = self
            .constraints
            .iter()
            .find(|constraint| !constraint.admits(value))?;
        Some(match violated {
            Constraint::AdmittedText(_) | Constraint::AdmittedIntegers(_) => {
                enum_failure(self.property)
            }
            // A LENGTH bound is reported with the bound the schema states and the length the
            // value actually carries, which is what the model validator's own diagnostic
            // states for those two keywords.
            Constraint::MinLength(bound) | Constraint::MaxLength(bound) => length_failure(
                self.property,
                violated.keyword(),
                *bound,
                characters(value),
            ),
            Constraint::Pattern(_) | Constraint::Minimum(_) => {
                failure(self.property, violated.keyword())
            }
        })
    }
}

/// One resource type's declared properties.
#[derive(Debug, Clone, Copy)]
struct TypeSchema {
    /// The type, as a request names it (`TypeName`).
    type_name: &'static str,
    /// EVERY property its schema declares, for a type NO provider of this emulator reads a
    /// model of property by property — a type whose resources live in this service's own
    /// store. Empty for a type a provider stands behind, whose declared set is that
    /// provider's ([`TypeSchema::declares`]).
    declared_properties: &'static [&'static str],
    /// Its properties whose VALUE this stage judges, in the order the schema publishes them
    /// — which is observable only in which property a model breaking several of them is
    /// reported for.
    properties: &'static [PropertySchema],
}

impl TypeSchema {
    /// Whether this type's schema declares `property` at all.
    ///
    /// For a type a provider stands behind the DECLARED SET is that provider's
    /// ([`super::native::declared_properties`]) — the module that reads a model of the type,
    /// property by property — so there is one catalogue of what the type declares and this
    /// stage cannot refuse as undeclared a property that module reads. A type no provider
    /// reads a model of has no such module, so its row states the set itself
    /// ([`TypeSchema::declared_properties`]).
    fn declares(&self, property: &str) -> bool {
        if !self.declared_properties.is_empty() {
            return self.declared_properties.contains(&property);
        }
        super::native::declared_properties(self.type_name).contains(&property)
    }
}

/// The character class `AWS::Logs::LogGroup`'s and `AWS::Logs::LogStream`'s schemas state for
/// a log group name (`"pattern": "^[\\.\\-_/#A-Za-z0-9]{1,512}"`, anchored at both ends): the
/// letters, digits and punctuation CloudWatch Logs holds a group name of, and nothing else —
/// so a name carrying a space, a colon or a wildcard is a name no model of either type can
/// state.
const LOG_GROUP_NAME_PATTERN: &str = r"^[\.\-_/#A-Za-z0-9]{1,512}\z";

/// The character class `AWS::Logs::LogStream`'s schema states for a log stream name
/// (`"pattern": "^[^:*]*"`, anchored at both ends): any character but the two CloudWatch Logs
/// keeps for addressing and matching.
const LOG_STREAM_NAME_PATTERN: &str = r"^[^:*]*\z";

/// The most characters a log group or log stream name may carry (`maxLength`), and the fewest
/// (`minLength`), as both Amazon CloudWatch Logs types' schemas state them.
const LOG_NAME_LENGTH: (usize, usize) = (1, 512);

/// The expression both CloudFormation HOOK resource types hold their type-name `Alias` to
/// (`AWS::CloudFormation::GuardHook` and `AWS::CloudFormation::LambdaHook` state the same one):
/// three `::`-separated segments of 2 to 64 letters and digits each, the first of which may not
/// begin with `aws` in any case — the namespace CloudFormation keeps for the extensions it
/// publishes itself, which is why an alias in it is refused as a name no model of either type
/// can state rather than as a name already taken.
///
/// The schema states that reservation as a NEGATIVE LOOKAHEAD over the whole name
/// (`^(?!(?i)aws)…`). The matcher this stage compiles with is a linear-time engine, which has no
/// lookahead, so the same language is spelled as the alternatives it admits: a first segment
/// whose first character is not `a`, one whose second is not `w`, one whose third is not `s`,
/// and `aw` itself — which between them are every 2-to-64-character segment that does not begin
/// with those three letters.
const HOOK_ALIAS_PATTERN: &str = concat!(
    r"^(?i)(?:[b-z0-9][a-z0-9]{1,63}|a[a-vx-z0-9][a-z0-9]{0,62}",
    r"|aw[a-rt-z0-9][a-z0-9]{0,61}|aw)",
    r"::[a-z0-9]{2,64}::[a-z0-9]{2,64}\z"
);

/// The resource types whose model this stage validates — see the module docs for what a row
/// carries and where it comes from.
const TYPE_SCHEMAS: &[TypeSchema] = &[
    // `AWS::CloudWatch::Alarm`: the metric alarm's own schema republishes the bounds
    // `cloudwatch:PutMetricAlarm` declares for the members it is built from — `AlarmName`
    // length 1..255, and the three counts of periods with a smallest value of one — and the
    // threshold the alarm compares against is a number rather than text.
    TypeSchema {
        type_name: "AWS::CloudWatch::Alarm",
        declared_properties: &[],
        properties: &[
            PropertySchema {
                property: "ActionsEnabled",
                declared: DeclaredType::Flag,
                constraints: &[],
            },
            PropertySchema {
                property: "AlarmName",
                declared: DeclaredType::Text,
                constraints: &[Constraint::MinLength(1), Constraint::MaxLength(255)],
            },
            PropertySchema {
                property: "ComparisonOperator",
                declared: DeclaredType::Text,
                constraints: &[],
            },
            PropertySchema {
                property: "DatapointsToAlarm",
                declared: DeclaredType::Integer,
                constraints: &[Constraint::Minimum(1.0)],
            },
            PropertySchema {
                property: "EvaluationPeriods",
                declared: DeclaredType::Integer,
                constraints: &[Constraint::Minimum(1.0)],
            },
            PropertySchema {
                property: "Period",
                declared: DeclaredType::Integer,
                constraints: &[Constraint::Minimum(1.0)],
            },
            PropertySchema {
                property: "Statistic",
                declared: DeclaredType::Text,
                constraints: &[],
            },
            PropertySchema {
                property: "Threshold",
                declared: DeclaredType::Number,
                constraints: &[],
            },
        ],
    },
    // The two CloudFormation HOOK resource types: a resource of either ACTIVATES a Hook under
    // the type-name `Alias` it states, and both schemas hold that alias to the same expression
    // ([`HOOK_ALIAS_PATTERN`]) — the one property of either type whose value a model of it can
    // break on its own.
    TypeSchema {
        type_name: "AWS::CloudFormation::GuardHook",
        declared_properties: &[],
        properties: &[PropertySchema {
            property: "Alias",
            declared: DeclaredType::Text,
            constraints: &[Constraint::Pattern(HOOK_ALIAS_PATTERN)],
        }],
    },
    TypeSchema {
        type_name: "AWS::CloudFormation::LambdaHook",
        declared_properties: &[],
        properties: &[PropertySchema {
            property: "Alias",
            declared: DeclaredType::Text,
            constraints: &[Constraint::Pattern(HOOK_ALIAS_PATTERN)],
        }],
    },
    // `AWS::Logs::LogGroup`: the name's class and length, the retention catalogue and the
    // class set — the last two being the value sets Amazon CloudWatch Logs' own API publishes,
    // read from that service rather than restated here — the bound on the key id, the two
    // switches the schema declares as flags, and the two policy properties it declares as a
    // document and a list of documents.
    TypeSchema {
        type_name: "AWS::Logs::LogGroup",
        declared_properties: &[],
        properties: &[
            PropertySchema {
                property: "BearerTokenAuthenticationEnabled",
                declared: DeclaredType::Flag,
                constraints: &[],
            },
            PropertySchema {
                property: "DataProtectionPolicy",
                declared: DeclaredType::Structure,
                constraints: &[],
            },
            PropertySchema {
                property: "DeletionProtectionEnabled",
                declared: DeclaredType::Flag,
                constraints: &[],
            },
            PropertySchema {
                property: "FieldIndexPolicies",
                declared: DeclaredType::Collection,
                constraints: &[],
            },
            PropertySchema {
                property: "KmsKeyId",
                declared: DeclaredType::Text,
                constraints: &[Constraint::MaxLength(256)],
            },
            PropertySchema {
                property: "LogGroupClass",
                declared: DeclaredType::Text,
                constraints: &[Constraint::AdmittedText(LOG_GROUP_CLASS_VALUES)],
            },
            PropertySchema {
                property: "LogGroupName",
                declared: DeclaredType::Text,
                constraints: &[
                    Constraint::MinLength(LOG_NAME_LENGTH.0),
                    Constraint::MaxLength(LOG_NAME_LENGTH.1),
                    Constraint::Pattern(LOG_GROUP_NAME_PATTERN),
                ],
            },
            PropertySchema {
                property: "RetentionInDays",
                declared: DeclaredType::Integer,
                constraints: &[Constraint::AdmittedIntegers(&RETENTION_IN_DAYS_VALUES)],
            },
        ],
    },
    // `AWS::Logs::LogStream`: the group the stream is in, held to the same name rule as the
    // group's own type, and the stream's own name.
    TypeSchema {
        type_name: "AWS::Logs::LogStream",
        declared_properties: &[],
        properties: &[
            PropertySchema {
                property: "LogGroupName",
                declared: DeclaredType::Text,
                constraints: &[
                    Constraint::MinLength(LOG_NAME_LENGTH.0),
                    Constraint::MaxLength(LOG_NAME_LENGTH.1),
                    Constraint::Pattern(LOG_GROUP_NAME_PATTERN),
                ],
            },
            PropertySchema {
                property: "LogStreamName",
                declared: DeclaredType::Text,
                constraints: &[
                    Constraint::MinLength(LOG_NAME_LENGTH.0),
                    Constraint::MaxLength(LOG_NAME_LENGTH.1),
                    Constraint::Pattern(LOG_STREAM_NAME_PATTERN),
                ],
            },
        ],
    },
    // `AWS::SSM::Parameter`: the two types a parameter of this resource type is of — the
    // encrypted type is not among them, the schema declaring only the two a template may
    // create — and the tiers AWS Systems Manager publishes for a parameter.
    TypeSchema {
        type_name: "AWS::SSM::Parameter",
        declared_properties: &[],
        properties: &[
            PropertySchema {
                property: "AllowedPattern",
                declared: DeclaredType::Text,
                constraints: &[],
            },
            PropertySchema {
                property: "Arn",
                declared: DeclaredType::Text,
                constraints: &[],
            },
            PropertySchema {
                property: "DataType",
                declared: DeclaredType::Text,
                constraints: &[],
            },
            PropertySchema {
                property: "Description",
                declared: DeclaredType::Text,
                constraints: &[],
            },
            PropertySchema {
                property: "Name",
                declared: DeclaredType::Text,
                constraints: &[],
            },
            PropertySchema {
                property: "Policies",
                declared: DeclaredType::Text,
                constraints: &[],
            },
            PropertySchema {
                property: "Tier",
                declared: DeclaredType::Text,
                constraints: &[Constraint::AdmittedText(PARAMETER_TIER_VALUES)],
            },
            PropertySchema {
                property: "Type",
                declared: DeclaredType::Text,
                constraints: &[Constraint::AdmittedText(PARAMETER_TYPES)],
            },
            PropertySchema {
                property: "Value",
                declared: DeclaredType::Text,
                constraints: &[],
            },
        ],
    },
    // `AWS::StepFunctions::StateMachine`: the name's length and the workflow types AWS Step
    // Functions publishes, read from that service's own model.
    TypeSchema {
        type_name: "AWS::StepFunctions::StateMachine",
        declared_properties: &[],
        properties: &[
            PropertySchema {
                property: "Arn",
                declared: DeclaredType::Text,
                constraints: &[],
            },
            PropertySchema {
                property: "DefinitionString",
                declared: DeclaredType::Text,
                constraints: &[],
            },
            PropertySchema {
                property: "Name",
                declared: DeclaredType::Text,
                constraints: &[],
            },
            PropertySchema {
                property: "RoleArn",
                declared: DeclaredType::Text,
                constraints: &[],
            },
            PropertySchema {
                property: "StateMachineName",
                declared: DeclaredType::Text,
                constraints: &[Constraint::MinLength(1), Constraint::MaxLength(80)],
            },
            PropertySchema {
                property: "StateMachineType",
                declared: DeclaredType::Text,
                constraints: &[Constraint::AdmittedText(STATE_MACHINE_TYPE_VALUES)],
            },
        ],
    },
    // `AWS::Scheduler::ScheduleGroup`: a schedule group is the name it answers to and the
    // tags it carries; its schema bounds that name's length and holds it to a character
    // class, and declares every other property of the type read-only — the ARN, the two
    // timestamps and the group's state, all of which EventBridge Scheduler computes.
    TypeSchema {
        type_name: SCHEDULE_GROUP,
        // The type's PROVIDER states the declared set ([`super::native`]).
        declared_properties: &[],
        properties: &[PropertySchema {
            property: "Name",
            declared: DeclaredType::Text,
            constraints: &[
                Constraint::MinLength(SCHEDULE_GROUP_NAME_LENGTH.0),
                Constraint::MaxLength(SCHEDULE_GROUP_NAME_LENGTH.1),
                Constraint::Pattern(SCHEDULE_GROUP_NAME_PATTERN),
            ],
        }],
    },
    // The two types that ARE the access policy of an Amazon SQS queue: each is the document
    // and the queue (or queues) it is installed on, and nothing else. Each declares the queue
    // property as the url it carries: a list of them for the type that names several, one
    // string for the type that names one. `PolicyDocument` is
    // declared as an object OR the JSON text of one, which is two types rather than the one
    // this stage's `type` keyword judges, so its value is left to the type's own handler.
    TypeSchema {
        type_name: QUEUE_POLICY,
        // The type's PROVIDER states the declared set ([`super::native`]).
        declared_properties: &[],
        properties: &[PropertySchema {
            property: "Queues",
            declared: DeclaredType::Collection,
            constraints: &[],
        }],
    },
    TypeSchema {
        type_name: QUEUE_INLINE_POLICY,
        declared_properties: &[],
        properties: &[PropertySchema {
            property: "Queue",
            declared: DeclaredType::Text,
            constraints: &[],
        }],
    },
    // `AWS::SecurityAgent::AgentSpace`: an agent space is the name it is created under, which
    // its schema declares `required` — the space is addressed by that name, so a model
    // without one describes no agent space at all — beside the description and tags a
    // declaration may carry, and the two collections the space holds for itself.
    TypeSchema {
        type_name: AGENT_SPACE,
        declared_properties: &["AgentSpaceId", "CreatedAt", "Description", "IntegratedResources", "Name", "Tags", "TargetDomainIds", "UpdatedAt"],
        properties: &[
            PropertySchema {
                property: "Description",
                declared: DeclaredType::Text,
                constraints: &[],
            },
            PropertySchema {
                property: "Name",
                declared: DeclaredType::Text,
                constraints: &[],
            },
        ],
    },
];

/// `AWS::Scheduler::ScheduleGroup`, the EventBridge Scheduler schedule group — named here
/// because the row above and the reading of its own name rule both state it.
pub const SCHEDULE_GROUP: &str = "AWS::Scheduler::ScheduleGroup";

/// `AWS::SecurityAgent::AgentSpace`, the agent space whose row is above.
pub const AGENT_SPACE: &str = "AWS::SecurityAgent::AgentSpace";

/// The fewest and the most characters a schedule group's `Name` may carry, as
/// [`SCHEDULE_GROUP`]'s schema states them (`minLength` 1, `maxLength` 64).
const SCHEDULE_GROUP_NAME_LENGTH: (usize, usize) = (1, 64);

/// The character class [`SCHEDULE_GROUP`]'s schema states for its `Name`
/// (`"pattern": "^[0-9a-zA-Z-_.]+$"`): letters, digits and the three punctuation characters
/// EventBridge Scheduler holds a group name of, and nothing else.
const SCHEDULE_GROUP_NAME_PATTERN: &str = r"^[0-9a-zA-Z\-_.]+\z";

/// The parameter types `AWS::SSM::Parameter`'s schema publishes: the two AWS Systems Manager
/// names that this resource type may be of, as that service's own model spells them.
const PARAMETER_TYPES: &[&str] = &[ssm::TYPE_STRING, ssm::TYPE_STRING_LIST];

/// The keyword an `enum` violation is stated under, which is the one class of failure the
/// validator reports with a composition line of its own ([`enum_failure`]).
const ENUM_KEYWORD: &str = "enum";

/// The LOCATION a failure about a property of the type itself is reported at: the root of the
/// document that was validated, which is the resource model the request carried.
///
/// Published to this module's siblings because a failure about a property of a NESTED object of
/// that document is reported at a JSON pointer BELOW this root
/// ([`super::list_handler_input`]), and the two locations are written the same way.
pub(super) const ROOT: &str = "#";

/// The diagnostic Cloud Control API refuses `model` as a resource of `type_name` with, or
/// `None` where the type's registry schema admits it.
///
/// The three keywords of the document's own root are judged in one order, so a model breaking
/// several of them is always reported for the same one: the VALUE of every property the model
/// carries first, then the properties it must carry, then the properties it may carry at all.
/// Within the first, the properties are judged in the order the type's row publishes them. The
/// members a NESTED object of the model must carry are judged last
/// ([`item_definition_failure`]), being a requirement of that object's own definition rather
/// than of the type's root.
///
/// A schema that states a CHOICE at its root beside those keywords is a COMPOSITION of the two,
/// and a model of the type has to satisfy every part of it: such a model is judged against the
/// whole composition and a failure of either part is reported as that composition's
/// ([`composed_root_failure`]).
pub fn model_validation_failure(type_name: &str, model: &Value) -> Option<String> {
    let properties = model.as_object()?;
    let stated = declared_keyword_failure(type_name, properties);
    // A schema that states a CHOICE beside the keywords of its own object is a COMPOSITION of
    // the two, so what the model is judged against is that composition rather than the object
    // alone ([`composed_root_failure`]). A type that states none is judged by the object.
    let compositions = ::service_common::cfn_provisioning::declared_root_compositions(type_name);
    if compositions.is_empty() {
        return stated;
    }
    composed_root_failure(stated.as_deref(), compositions, properties)
}

/// The diagnostic the KEYWORDS of the type's own object state about `properties`, or `None`
/// where they admit it: the three keywords of the document's root and the `required` of the
/// definition its items are of, in the order [`model_validation_failure`] documents.
fn declared_keyword_failure(
    type_name: &str,
    properties: &::serde_json::Map<String, Value>,
) -> Option<String> {
    let schema = TYPE_SCHEMAS
        .iter()
        .find(|schema| schema.type_name == type_name);
    let value_failure = schema.and_then(|schema| {
        schema.properties.iter().find_map(|property| {
            properties
                .get(property.property)
                .and_then(|value| property.failure(value))
        })
    });
    if value_failure.is_some() {
        return value_failure;
    }
    // The properties the type's schema declares `required`, read from the workspace's own
    // record of that list ([`required_properties`]) rather than from a row of the table above:
    // the list the CloudFormation registry publishes as the type's `required` is what a client
    // reads to learn what a resource of the type cannot be created without, so a model that
    // omits one of them is refused for every type that list is recorded for — whether or not
    // this stage judges the VALUE of any of that type's properties.
    if let Some(missing) = required_properties(type_name)
        .iter()
        .find(|required| !properties.contains_key(**required))
    {
        return Some(required_failure(missing));
    }
    if let Some(failure) = item_definition_failure(properties) {
        return Some(failure);
    }
    let schema = schema?;
    properties
        .keys()
        .find(|property| !schema.declares(property))
        .map(|extraneous| extraneous_failure(extraneous))
}

/// The diagnostic the COMPOSITION a type's schema root IS states about a model, for a type
/// whose schema states a choice beside the keywords of its own object.
///
/// Such a root is satisfied only by a model that satisfies BOTH parts — the object's own
/// keywords and each choice the schema states — so a model failing either is reported as that
/// composition: how many of its subschemas the model matched, and then the failure of each one
/// it did not, the object's own clauses first and each unmade choice after them.
///
/// `stated` is what the object's keywords said about the model ([`declared_keyword_failure`]),
/// `None` where they admitted it. The answer is `None` only where every subschema of the root
/// admits the model.
fn composed_root_failure(
    stated: Option<&str>,
    compositions: &'static [DeclaredComposition],
    properties: &::serde_json::Map<String, Value>,
) -> Option<String> {
    let unmade: Vec<String> = compositions
        .iter()
        .filter_map(|composition| unmade_choice_clause(composition, properties))
        .collect();
    if stated.is_none() && unmade.is_empty() {
        return None;
    }
    // The subschemas of the root are the object's own keywords and one per choice the schema
    // states, so the matched count is however many of them the model satisfied.
    let subschemas = compositions.len() + 1;
    let matched = usize::from(stated.is_none()) + compositions.len() - unmade.len();
    let mut clauses = vec![composition_clause(ROOT, matched, subschemas)];
    clauses.extend(stated.map(|stated| stated_clauses(stated).to_string()));
    clauses.extend(unmade);
    Some(diagnostic(&clauses))
}

/// How the validator states a CHOICE a schema leaves a model which the model did not make: the
/// criterion the keyword states, in the validator's own words — `oneOf` is satisfied by exactly
/// one subschema and `anyOf` by at least one, so each reports what it found instead.
///
/// A subschema of such a choice states the properties a model taking that branch carries, so
/// the branches a model matches are the ones whose every property it names. `None` where the
/// model made the choice.
fn unmade_choice_clause(
    composition: &DeclaredComposition,
    properties: &::serde_json::Map<String, Value>,
) -> Option<String> {
    let subschemas = composition.subschemas.len();
    let matched = composition
        .subschemas
        .iter()
        .filter(|required| {
            required
                .iter()
                .all(|property| properties.contains_key(*property))
        })
        .count();
    match composition.keyword {
        CompositionKeyword::OneOf if matched != 1 => Some(format!(
            "{ROOT}: {ROOT}: {matched} subschemas matched instead of one"
        )),
        CompositionKeyword::AnyOf if matched == 0 => Some(format!(
            "{ROOT}: {ROOT}: no subschema matched out of the total {subschemas} subschemas"
        )),
        CompositionKeyword::OneOf | CompositionKeyword::AnyOf => None,
    }
}

/// Where one ITEM of a list-valued property sits in the validated document: the property's own
/// location followed by the item's position in the list, written like every other pointer this
/// module states — relative to the root of the validated document ([`ROOT`]).
///
/// The pointer is what tells a client WHICH element of a submitted model the validator judged,
/// and it is the location every clause about that item, or about a member of it, is stated at.
fn item_pointer(property: &str, position: usize) -> String {
    format!("{property}/{position}")
}

/// How the validator states a member a nested definition declares `required` which the item does
/// not carry: its own required-key clause, at the JSON pointer of the ITEM the key is missing
/// from.
///
/// The same clause the root states for a property the type's schema requires
/// ([`required_failure`]), located one level down: a schema states requirements at every level it
/// defines, and the only thing that changes with the level is where the clause is reported.
fn item_required_failure(property: &str, position: usize, member: &str) -> String {
    format!(
        "Model validation failed {}",
        required_key_clause_at(
            &format!("{ROOT}/{}", item_pointer(property, position)),
            member
        )
    )
}

/// The diagnostic the reading of a property's ITEMS refuses `properties` with, or `None` where
/// every item of every such property carries what its definition declares.
///
/// The validation of a model against the type's schema does not stop at the document's root: a
/// schema states requirements at every level it defines, and an item of a list-valued property
/// is an object of a definition with `required` members of its own. So an item missing one is
/// refused HERE, before the request is admitted, rather than accepted and failed by the handler
/// once the work falls due — a malformed desired state must not provision a resource whose
/// properties are not what the caller described.
///
/// Which definition those items are of, and which members that definition declares `required`,
/// is read from the workspace's own record of what a schema declares
/// ([`::service_common::cfn_provisioning::declared_item_definition`]) — the same record the
/// root `required` above comes from, so one catalogue answers for every level of a schema and a
/// row cannot drift from it. Each such member is declared `string`, so the ways an item can
/// break its definition are the three stated at that level: a member the item does not carry at
/// all is the required-key clause ([`item_required_failure`]), located at the ITEM; a member
/// carrying a value of another JSON type is the type clause, located at the MEMBER — exactly as
/// the root states both for a property of the type itself; and a member carried with NO VALUE
/// is the item reader's own sentence ([`null_item_member_failure`]).
///
/// Fail-open, as every schema reading in this module is: a property the record states no item
/// definition for, one whose value is not a list of objects (a type whose schema carries its
/// tags as a MAP of key to value), and an item that is not an object at all are each left to the
/// owning service's handler.
fn item_definition_failure(properties: &::serde_json::Map<String, Value>) -> Option<String> {
    properties.iter().find_map(|(property, value)| {
        let (definition, required) =
            ::service_common::cfn_provisioning::declared_item_definition(property)?;
        value
            .as_array()?
            .iter()
            .enumerate()
            .find_map(|(position, item)| {
                let item = item.as_object()?;
                required
                    .iter()
                    .find(|member| !item.get(**member).is_some_and(Value::is_string))
                    .map(|member| match item.get(*member) {
                        // A member the item names with NO VALUE never reaches the schema's
                        // `type` keyword: the reader of the item's own definition states it
                        // ([`null_item_member_failure`]).
                        Some(Value::Null) => null_item_member_failure(definition, member),
                        // A member the item names with a value of another JSON type is judged by
                        // the `type` keyword, at that member's own pointer.
                        Some(carried) => type_failure(
                            &format!("{}/{member}", item_pointer(property, position)),
                            DeclaredType::Text.name(),
                            found_type(carried),
                        ),
                        None => item_required_failure(property, position, member),
                    })
            })
    })
}

/// How the reader of an ITEM of a list-valued property states a member that item carries with no
/// value at all: its own fixed sentence, naming the member and the definition the item is of.
///
/// RECORDED behaviour, and the one failure of an item the schema's own keywords do NOT report:
/// a member carried as JSON `null` has a value of no type to hold against the `string` the
/// definition declares, so what refuses it is the reader of the items themselves, which requires
/// the member to be a string with a value. The fixed text is `'`, `' in `, ` must be a non-null
/// string.`; the variable parts are the MEMBER the item left empty and the definition its items
/// are of, written as that definition names itself. The two failures the schema's keywords DO
/// report keep their own clauses: a member the item does not carry at all is the required-key
/// clause at that item ([`item_required_failure`]), and a member carrying a value of another
/// JSON type is the type clause at that member ([`type_failure`]).
fn null_item_member_failure(definition: &str, member: &str) -> String {
    format!(
        "'{member}' in {} must be a non-null string.",
        definition.to_ascii_lowercase()
    )
}

/// The properties the registry schema of `type_name` declares `required`: the ones a model of
/// the type cannot be without, in the order the schema lists them.
///
/// Read from the workspace's own record of that list
/// ([`::service_common::cfn_provisioning::declared_required_properties`]) rather than held
/// again here, so the list the CloudFormation registry publishes as the type's `required` and
/// the list this stage holds a model to are one. A type that record states nothing for
/// requires nothing of a model.
fn required_properties(type_name: &str) -> &'static [&'static str] {
    ::service_common::cfn_provisioning::declared_required_properties(type_name).unwrap_or_default()
}

/// How the model validator states a property the model must carry and does not: the key it
/// looked for, at the root of the document it looked in.
fn required_failure(property: &str) -> String {
    format!("Model validation failed {}", required_key_clause(property))
}

/// The validator's clause ALONE for a key it looked for and did not find — the key and the
/// location it looked at.
///
/// Published because TWO stages state it, each wording its own sentence around the same clause:
/// the validation of a resource model against the type's schema ([`required_failure`]), and the
/// reading a type's LIST handler makes of the model a listing carries
/// ([`super::list_handler_input`]). Held once so the two cannot drift apart.
pub fn required_key_clause(property: &str) -> String {
    required_key_clause_at(ROOT, property)
}

/// The same clause for a key the validator looked for inside a NESTED object of the validated
/// document: `location` is that object's JSON pointer, which is what tells a client WHICH object
/// of the model the key is missing from.
///
/// A schema states requirements at every level it defines, not only at the root, so the location
/// is a parameter rather than the root above: a key missing from an object two levels down is
/// reported there ([`super::list_handler_input`]).
pub fn required_key_clause_at(location: &str, property: &str) -> String {
    format!("({location}: required key [{property}] not found)")
}

/// Whether `type_name`'s recorded schema leaves `property` for the SERVICE to name: a property
/// that schema declares and does NOT declare `required`.
///
/// Asked where a create has to decide whether a property of the type's primary identifier the
/// desired state does not carry is one the caller had to supply or one the service names itself
/// ([`super::primary_identifiers::derive_compound_identifier`]). A property the schema declares
/// `required` is the caller's, and is refused by the validation above before any identifier is
/// derived; a type whose schema this stage does not record answers `false`, the position every
/// catalogue of this crate takes about what it does not state, so such a type is treated exactly
/// as it was.
pub fn property_left_to_the_service(type_name: &str, property: &str) -> bool {
    TYPE_SCHEMAS
        .iter()
        .find(|schema| schema.type_name == type_name)
        .is_some_and(|schema| {
            schema.declares(property) && !required_properties(type_name).contains(&property)
        })
}

/// How the model validator states a property the type's schema does not declare: a schema
/// that permits no additional property refuses the key itself, at the root of the document
/// that carried it.
fn extraneous_failure(property: &str) -> String {
    format!("Model validation failed ({ROOT}: extraneous key [{property}] is not permitted)")
}

/// How the model validator states a value outside a constraint its schema declares: its own
/// fixed text, around the JSON pointer of the offending property in the validated document
/// and the name of the schema keyword the value failed.
fn failure(pointer: &str, keyword: &str) -> String {
    diagnostic(&[keyword_clause(pointer, keyword)])
}

/// How the model validator states a value outside a LENGTH bound its schema declares: the
/// keyword, the bound that keyword states and the length the value actually carries — which is
/// what the validator reports for `minLength` and `maxLength`, where the two numbers are what
/// tell a caller by how much the value is off.
fn length_failure(pointer: &str, keyword: &str, bound: usize, actual: usize) -> String {
    format!(
        "Model validation failed ({ROOT}/{pointer}: expected {keyword}: {bound}, actual: \
         {actual})"
    )
}

/// How many characters `value` carries, for a diagnostic about a length bound; none for a
/// value that is not text, which a length keyword states nothing about.
fn characters(value: &Value) -> usize {
    value.as_str().map_or(0, |text| text.chars().count())
}

/// How the model validator states a value outside the set its schema publishes: the
/// composition the validator matched the value against first, and then the constraint that
/// failed — two lines, both located at the offending property.
fn enum_failure(pointer: &str) -> String {
    composition_failure(pointer, 1, &[keyword_clause(pointer, ENUM_KEYWORD)])
}

/// How the model validator states a value whose JSON type is not the one its schema declares:
/// the type the schema declared and the type of the value it found.
fn type_failure(pointer: &str, declared: &str, found: &str) -> String {
    diagnostic(&[type_clause(pointer, declared, found)])
}

/// How many subschemas a property whose schema publishes a value SET is composed of: the one
/// that gives the value its type and the one that enumerates the values it may be.
const COMPOSED_SUBSCHEMAS: usize = 2;

/// How the model validator states a failure about a property its schema states as a
/// COMPOSITION: how many of the composition's subschemas the value matched, and then the
/// failure of each one it did not — one line each, all located at the offending property.
fn composition_failure(pointer: &str, matched: usize, failures: &[String]) -> String {
    let mut clauses = vec![composition_clause(
        &format!("{ROOT}/{pointer}"),
        matched,
        COMPOSED_SUBSCHEMAS,
    )];
    clauses.extend(failures.iter().cloned());
    diagnostic(&clauses)
}

/// One clause of a diagnostic about a document, or a value, its schema states as a COMPOSITION:
/// how many of the composition's subschemas it matched, out of how many there are, at the
/// location the composition is stated for — the root of the validated document itself for a
/// choice the type's schema states beside its own keywords, and a property's pointer for a
/// value whose own schema is a composition.
fn composition_clause(location: &str, matched: usize, subschemas: usize) -> String {
    format!("{location}: {ROOT}: only {matched} subschema matches out of {subschemas}")
}

/// One clause of a diagnostic about a value whose JSON type is not the declared one.
fn type_clause(pointer: &str, declared: &str, found: &str) -> String {
    format!("{ROOT}/{pointer}: expected type: {declared}, found: {found}")
}

/// One clause of a diagnostic about a value outside a constraint the schema states under
/// `keyword`.
fn keyword_clause(pointer: &str, keyword: &str) -> String {
    format!("{ROOT}/{pointer}: failed validation constraint for keyword [{keyword}]")
}

/// The text the validator's envelope opens with, and the character it closes with: one
/// envelope per refusal, with every clause of it inside ([`diagnostic`]).
const DIAGNOSTIC_OPENING: &str = "Model validation failed (";
const DIAGNOSTIC_CLOSING: char = ')';

/// The validator's own envelope around the clauses of one diagnostic, which it writes one to
/// a line.
fn diagnostic(clauses: &[String]) -> String {
    format!(
        "{DIAGNOSTIC_OPENING}{}{DIAGNOSTIC_CLOSING}",
        clauses.join("\n")
    )
}

/// The clauses INSIDE that envelope, for a diagnostic that is itself one part of a larger one.
///
/// A diagnostic about the document's root is RESTATED inside the diagnostic of the composition
/// that root is ([`composed_root_failure`]): the validator writes one envelope per refusal, so
/// what the outer statement carries are the clauses of the inner one. Text that is not such a
/// statement is carried through as it stands.
fn stated_clauses(stated: &str) -> &str {
    stated
        .strip_prefix(DIAGNOSTIC_OPENING)
        .and_then(|clauses| clauses.strip_suffix(DIAGNOSTIC_CLOSING))
        .unwrap_or(stated)
}

/// Whether `text` matches the whole regular expression `pattern` a schema declares.
///
/// The expressions are the catalogue's own, compiled ONCE into
/// [`PATTERN_MATCHERS`]; a pattern that would not compile is one this stage judges nothing
/// by, so the value is left to the owning service rather than refused by a broken rule.
fn matches_pattern(pattern: &str, text: &str) -> bool {
    pattern_matchers()
        .get(pattern)
        .is_none_or(|matcher| matcher.is_match(text))
}

/// The compiled form of every `pattern` the catalogue declares, keyed by the expression
/// itself.
static PATTERN_MATCHERS: OnceLock<BTreeMap<&'static str, ::regex::Regex>> = OnceLock::new();

/// [`PATTERN_MATCHERS`], compiled on first use.
fn pattern_matchers() -> &'static BTreeMap<&'static str, ::regex::Regex> {
    PATTERN_MATCHERS.get_or_init(|| {
        declared_patterns()
            .filter_map(|pattern| {
                ::regex::Regex::new(pattern)
                    .ok()
                    .map(|matcher| (pattern, matcher))
            })
            .collect()
    })
}

/// Every regular expression the catalogue declares.
fn declared_patterns() -> impl Iterator<Item = &'static str> {
    TYPE_SCHEMAS
        .iter()
        .flat_map(|schema| schema.properties)
        .flat_map(|property| property.constraints)
        .filter_map(|constraint| match constraint {
            Constraint::Pattern(pattern) => Some(*pattern),
            _ => None,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a model that is not a model of the type is refused with the validator's own
    /// diagnostic naming what it failed — a value outside a constraint or the declared JSON
    /// type, a required key the model does not carry, or a key the schema does not declare —
    /// whichever type, property and keyword it is; and a model the schema admits is refused
    /// by nothing here. A member an ITEM of a list-valued property carries with no value at
    /// all is the one failure the schema's keywords do not state, so the reader of those items
    /// states it instead, in its own sentence.
    ///
    /// The rows span every keyword the catalogue states, across several types, each keyword's
    /// own admitted side, and the three ways one item can break the definition its items are
    /// of.
    #[test]
    fn a_model_outside_the_declared_schema_is_refused_naming_what_it_failed() {
        let cases: &[(&str, &str, Value, Option<String>)] = &[
            (
                "a log group name carrying a character the class excludes",
                "AWS::Logs::LogGroup",
                ::serde_json::json!({"LogGroupName": "orders:1"}),
                Some(failure("LogGroupName", "pattern")),
            ),
            (
                "a log group name of the punctuation the class admits",
                "AWS::Logs::LogGroup",
                ::serde_json::json!({"LogGroupName": "/orders.v2-1_a/#b"}),
                None,
            ),
            (
                "an empty log group name",
                "AWS::Logs::LogGroup",
                ::serde_json::json!({"LogGroupName": ""}),
                Some(length_failure("LogGroupName", "minLength", 1, 0)),
            ),
            (
                "a log group name one character past the most it may carry",
                "AWS::Logs::LogGroup",
                ::serde_json::json!({"LogGroupName": "g".repeat(513)}),
                Some(length_failure("LogGroupName", "maxLength", 512, 513)),
            ),
            (
                "a log group name of exactly the most it may carry",
                "AWS::Logs::LogGroup",
                ::serde_json::json!({"LogGroupName": "g".repeat(512)}),
                None,
            ),
            (
                "a retention outside the published catalogue",
                "AWS::Logs::LogGroup",
                ::serde_json::json!({"LogGroupName": "orders", "RetentionInDays": 2}),
                Some(enum_failure("RetentionInDays")),
            ),
            (
                "a retention the catalogue publishes",
                "AWS::Logs::LogGroup",
                ::serde_json::json!({"LogGroupName": "orders", "RetentionInDays": 400}),
                None,
            ),
            (
                "a retention that is not a whole number, which no subschema admits either",
                "AWS::Logs::LogGroup",
                ::serde_json::json!({"LogGroupName": "orders", "RetentionInDays": 1.5}),
                Some(composition_failure(
                    "RetentionInDays",
                    0,
                    &[
                        type_clause("RetentionInDays", "Integer", "Number"),
                        keyword_clause("RetentionInDays", ENUM_KEYWORD),
                    ],
                )),
            ),
            (
                "a log group class outside the published set",
                "AWS::Logs::LogGroup",
                ::serde_json::json!({"LogGroupName": "orders", "LogGroupClass": "PLATINUM"}),
                Some(enum_failure("LogGroupClass")),
            ),
            (
                "a log stream name carrying a character the class excludes",
                "AWS::Logs::LogStream",
                ::serde_json::json!({"LogGroupName": "orders", "LogStreamName": "host:1"}),
                Some(failure("LogStreamName", "pattern")),
            ),
            (
                "a parameter type the resource type does not publish",
                "AWS::SSM::Parameter",
                ::serde_json::json!({"Name": "/orders/db", "Type": "SecureString"}),
                Some(enum_failure("Type")),
            ),
            (
                "a parameter tier the owning service publishes",
                "AWS::SSM::Parameter",
                ::serde_json::json!({
                    "Name": "/orders/db",
                    "Type": "String",
                    "Value": "v",
                    "Tier": "Intelligent-Tiering",
                }),
                None,
            ),
            (
                "a parameter value stated as a number where the schema declares text",
                "AWS::SSM::Parameter",
                ::serde_json::json!({"Name": "/orders/db", "Type": "String", "Value": 12_345}),
                Some(type_failure("Value", "String", "Integer")),
            ),
            (
                "a parameter model carrying no value at all",
                "AWS::SSM::Parameter",
                ::serde_json::json!({"Name": "/orders/db", "Type": "String"}),
                Some(required_failure("Value")),
            ),
            (
                "a parameter model carrying no type, the first required key the schema lists",
                "AWS::SSM::Parameter",
                ::serde_json::json!({"Name": "/orders/db", "Value": "v"}),
                Some(required_failure("Type")),
            ),
            (
                "a parameter model carrying a property the schema does not declare",
                "AWS::SSM::Parameter",
                ::serde_json::json!({
                    "Name": "/orders/db",
                    "Type": "String",
                    "Value": "v",
                    "NotAProperty": "x",
                }),
                Some(extraneous_failure("NotAProperty")),
            ),
            (
                "a parameter model carrying every property the schema declares",
                "AWS::SSM::Parameter",
                ::serde_json::json!({
                    "Name": "/orders/db",
                    "Type": "String",
                    "Value": "v",
                    "AllowedPattern": "^v$",
                    "DataType": "text",
                    "Description": "the database",
                    "Tier": "Standard",
                    "Tags": {"team": "orders"},
                }),
                None,
            ),
            (
                "a log group model carrying a property the schema does not declare",
                "AWS::Logs::LogGroup",
                ::serde_json::json!({"LogGroupName": "orders", "Flavour": "vanilla"}),
                Some(extraneous_failure("Flavour")),
            ),
            // The three ways ONE ITEM of a list-valued property can break the definition its
            // items are of, each stated by the reading that owns it: the schema's required-key
            // clause, the schema's type clause, and the item reader's own sentence for a member
            // carried with no value at all.
            (
                "a tag entry carrying no Key at all",
                "AWS::Logs::LogGroup",
                ::serde_json::json!({
                    "LogGroupName": "orders",
                    "Tags": [{"Value": "orders"}],
                }),
                Some(item_required_failure("Tags", 0, "Key")),
            ),
            (
                "a tag entry whose Key is a value of another JSON type",
                "AWS::Logs::LogGroup",
                ::serde_json::json!({
                    "LogGroupName": "orders",
                    "Tags": [{"Key": 7, "Value": "orders"}],
                }),
                Some(type_failure("Tags/0/Key", "String", "Integer")),
            ),
            (
                "a tag entry whose Key carries no value",
                "AWS::Logs::LogGroup",
                ::serde_json::json!({
                    "LogGroupName": "orders",
                    "Tags": [{"Key": null, "Value": "orders"}],
                }),
                Some(null_item_member_failure("Tag", "Key")),
            ),
            (
                "a later tag entry whose Value carries no value",
                "AWS::Logs::LogGroup",
                ::serde_json::json!({
                    "LogGroupName": "orders",
                    "Tags": [{"Key": "team", "Value": "orders"}, {"Key": "owner", "Value": null}],
                }),
                Some(null_item_member_failure("Tag", "Value")),
            ),
            (
                "a log stream model naming no group to be in",
                "AWS::Logs::LogStream",
                ::serde_json::json!({"LogStreamName": "host-1"}),
                Some(required_failure("LogGroupName")),
            ),
            (
                "a threshold stated as text",
                "AWS::CloudWatch::Alarm",
                ::serde_json::json!({"AlarmName": "cpu", "Threshold": "80"}),
                Some(type_failure("Threshold", "Number", "String")),
            ),
            (
                "a threshold stated as a whole number, which a number admits",
                "AWS::CloudWatch::Alarm",
                ::serde_json::json!({
                    "AlarmName": "cpu",
                    "ComparisonOperator": "GreaterThanThreshold",
                    "EvaluationPeriods": 1,
                    "Threshold": 80,
                }),
                None,
            ),
            (
                "an alarm that enables its actions with text rather than a flag",
                "AWS::CloudWatch::Alarm",
                ::serde_json::json!({
                    "AlarmName": "cpu",
                    "ComparisonOperator": "GreaterThanThreshold",
                    "EvaluationPeriods": 1,
                    "ActionsEnabled": "true",
                }),
                Some(type_failure("ActionsEnabled", "Boolean", "String")),
            ),
            (
                "an alarm comparing nothing: the first required key the schema lists",
                "AWS::CloudWatch::Alarm",
                ::serde_json::json!({"AlarmName": "cpu", "EvaluationPeriods": 1}),
                Some(required_failure("ComparisonOperator")),
            ),
            (
                "an alarm evaluating over no periods",
                "AWS::CloudWatch::Alarm",
                ::serde_json::json!({
                    "AlarmName": "cpu",
                    "ComparisonOperator": "GreaterThanThreshold",
                }),
                Some(required_failure("EvaluationPeriods")),
            ),
            (
                "no period at all to evaluate over",
                "AWS::CloudWatch::Alarm",
                ::serde_json::json!({"AlarmName": "cpu", "EvaluationPeriods": 0}),
                Some(failure("EvaluationPeriods", "minimum")),
            ),
            (
                "the fewest periods the alarm may evaluate over",
                "AWS::CloudWatch::Alarm",
                ::serde_json::json!({
                    "AlarmName": "cpu",
                    "ComparisonOperator": "GreaterThanThreshold",
                    "EvaluationPeriods": 1,
                }),
                None,
            ),
            (
                "a workflow type Step Functions does not publish",
                "AWS::StepFunctions::StateMachine",
                ::serde_json::json!({"StateMachineType": "BATCH"}),
                Some(enum_failure("StateMachineType")),
            ),
            (
                "a state machine name past the most it may carry",
                "AWS::StepFunctions::StateMachine",
                ::serde_json::json!({"StateMachineName": "s".repeat(81)}),
                Some(length_failure("StateMachineName", "maxLength", 80, 81)),
            ),
            (
                "a state machine naming no role to run as",
                "AWS::StepFunctions::StateMachine",
                ::serde_json::json!({
                    "StateMachineName": "orders",
                    "DefinitionString": "{}",
                }),
                Some(required_failure("RoleArn")),
            ),
            (
                "a state machine model the schema admits every part of",
                "AWS::StepFunctions::StateMachine",
                ::serde_json::json!({
                    "StateMachineName": "orders",
                    "StateMachineType": "STANDARD",
                    "RoleArn": "arn:aws:iam::123456789012:role/states",
                    "DefinitionString": "{}",
                }),
                None,
            ),
            (
                "a retention of no value at all, which satisfies neither subschema",
                "AWS::Logs::LogGroup",
                ::serde_json::json!({"LogGroupName": "orders", "RetentionInDays": Value::Null}),
                Some(composition_failure(
                    "RetentionInDays",
                    0,
                    &[
                        type_clause("RetentionInDays", "Integer", "Null"),
                        keyword_clause("RetentionInDays", ENUM_KEYWORD),
                    ],
                )),
            ),
            (
                "a data protection policy of no value at all, at a property typed as a document",
                "AWS::Logs::LogGroup",
                ::serde_json::json!({
                    "LogGroupName": "orders",
                    "DataProtectionPolicy": Value::Null,
                }),
                Some(type_failure("DataProtectionPolicy", "JSONObject", "Null")),
            ),
            (
                "field index policies stated as a document where the schema declares a list",
                "AWS::Logs::LogGroup",
                ::serde_json::json!({
                    "LogGroupName": "orders",
                    "FieldIndexPolicies": {"Fields": []},
                }),
                Some(type_failure("FieldIndexPolicies", "JSONArray", "JSONObject")),
            ),
            (
                "a type the catalogue holds no row for",
                "AWS::SQS::Queue",
                ::serde_json::json!({"QueueName": "orders:1", "Flavour": "vanilla"}),
                None,
            ),
            (
                "a model that is not an object of properties at all",
                "AWS::Logs::LogGroup",
                Value::Null,
                None,
            ),
        ];
        for (case, type_name, model, expected) in cases {
            let refused = model_validation_failure(type_name, model);
            assert_eq!(
                refused.as_deref(),
                expected.as_deref(),
                "case {case:?}: expected {expected:?}, got {refused:?}"
            );
        }
    }

    /// The diagnostics themselves: fixed text around the property's pointer and the keyword,
    /// with nothing of one request in them.
    #[test]
    fn the_diagnostics_are_the_validators_own_wording() {
        assert_eq!(
            failure("LogGroupName", "pattern"),
            "Model validation failed (#/LogGroupName: failed validation constraint for keyword \
             [pattern])",
            "expected the validator's wording for a failed constraint"
        );
        assert_eq!(
            type_failure("Threshold", "Number", "String"),
            "Model validation failed (#/Threshold: expected type: Number, found: String)",
            "expected the validator's wording for a declared type"
        );
        assert_eq!(
            enum_failure("Tier"),
            "Model validation failed (#/Tier: #: only 1 subschema matches out of 2\n#/Tier: \
             failed validation constraint for keyword [enum])",
            "expected the validator's wording for a published set"
        );
        assert_eq!(
            composition_failure(
                "Tier",
                0,
                &[
                    type_clause("Tier", "String", "Null"),
                    keyword_clause("Tier", ENUM_KEYWORD),
                ],
            ),
            "Model validation failed (#/Tier: #: only 0 subschema matches out of 2\n#/Tier: \
             expected type: String, found: Null\n#/Tier: failed validation constraint for \
             keyword [enum])",
            "expected the validator's wording for a value no subschema of a composition admits"
        );
        assert_eq!(
            required_failure("Value"),
            "Model validation failed (#: required key [Value] not found)",
            "expected the validator's wording for a required key"
        );
        assert_eq!(
            extraneous_failure("NotAProperty"),
            "Model validation failed (#: extraneous key [NotAProperty] is not permitted)",
            "expected the validator's wording for an undeclared key"
        );
    }

    /// Every regular expression the catalogue declares compiles, so no row is a rule this
    /// stage silently judges nothing by.
    #[test]
    fn every_declared_pattern_compiles() {
        for pattern in declared_patterns() {
            assert!(
                pattern_matchers().contains_key(pattern),
                "case {pattern:?}: expected the declared expression to compile"
            );
        }
    }

    /// Every type this stage holds a model to is a type the REGISTRY holds a record for: the
    /// schema a model is validated against is that record's own, so a row for a type the
    /// registry answered nothing for would be a rule no request could ever reach — the type is
    /// resolved before any model is read (`crate::state::type_is_registered`).
    #[test]
    fn every_type_this_stage_judges_is_one_the_registry_holds() {
        for schema in TYPE_SCHEMAS {
            assert!(
                crate::state::type_is_registered(schema.type_name),
                "case {:?}: a type whose model this stage judges must be one the registry holds",
                schema.type_name
            );
        }
    }

    /// Every row names one type once and every property of a row once, every property it
    /// judges and every required key is one the type DECLARES, and a row's declared
    /// constraints are ones its declared type can fail: a length or a pattern over a number,
    /// or a smallest value over text, would be a rule nothing could break.
    #[test]
    fn every_row_states_constraints_its_declared_type_can_fail() {
        for schema in TYPE_SCHEMAS {
            let rows = TYPE_SCHEMAS
                .iter()
                .filter(|other| other.type_name == schema.type_name)
                .count();
            assert_eq!(
                rows, 1,
                "case {:?}: expected one row per type, got {rows}",
                schema.type_name
            );
            for property in schema.properties {
                let named = schema
                    .properties
                    .iter()
                    .filter(|other| other.property == property.property)
                    .count();
                assert_eq!(
                    named, 1,
                    "case {:?}: expected one row per property, got {named} for {:?}",
                    schema.type_name, property.property
                );
                for constraint in property.constraints {
                    let fits = matches!(
                        (property.declared, constraint),
                        (
                            DeclaredType::Text,
                            Constraint::Pattern(_)
                                | Constraint::AdmittedText(_)
                                | Constraint::MinLength(_)
                                | Constraint::MaxLength(_),
                        ) | (
                            DeclaredType::Integer | DeclaredType::Number,
                            Constraint::AdmittedIntegers(_) | Constraint::Minimum(_),
                        )
                    );
                    assert!(
                        fits,
                        "case {:?}: {:?} declares {:?}, which a {:?} cannot fail",
                        schema.type_name,
                        property.property,
                        constraint,
                        property.declared
                    );
                }
            }
            // A property whose value this row judges is one the type declares: a row judging
            // a property the type does not have would be a rule nothing can reach.
            for property in schema.properties {
                assert!(
                    schema.declares(property.property),
                    "case {:?}: {:?} is judged and not declared",
                    schema.type_name,
                    property.property
                );
            }
            // And every required key is a property the type declares: a key no model could
            // satisfy without being refused as extraneous would be a rule nothing can pass.
            for required in required_properties(schema.type_name) {
                assert!(
                    schema.declares(required),
                    "case {:?}: {required:?} is required and not declared",
                    schema.type_name
                );
            }
            // A type this stage judges states its declared set somewhere, or the keyword
            // that rests on it would judge nothing: the type's PROVIDER where one stands
            // behind it, and the row itself for a type no provider reads a model of.
            assert!(
                !schema.declared_properties.is_empty()
                    || !crate::state::native::declared_properties(schema.type_name).is_empty(),
                "case {:?}: expected the type's declared properties to be stated",
                schema.type_name
            );
        }
    }

    /// The DECLARED SET each row rests on carries every property the resource type's schema
    /// states, checked against the OTHER reading of that schema this emulator holds: the
    /// complete property set the CloudFormation service judges a template's property document
    /// against (`property_validation::declared_properties`). The two stages judge different
    /// documents — a template's declaration there, a resource model here — and under different
    /// rules, but the set of properties the type HAS is the schema's, so neither may name a
    /// property the other does not.
    ///
    /// Stated one way round: a property that catalogue declares and this one does not would
    /// be refused as extraneous by this stage while the real service accepts it. This one MAY
    /// declare more, since a property the read handler of this API reports is part of the
    /// model a client round-trips here and not of a template's declaration.
    #[test]
    fn the_declared_set_carries_every_property_the_other_reading_of_the_schema_states() {
        for other in
            ::service_com_amazonaws_cloudformation_cloudformation::state::property_validation::declared_properties::DECLARED_PROPERTIES
        {
            let Some(schema) = TYPE_SCHEMAS
                .iter()
                .find(|schema| schema.type_name == other.resource_type)
            else {
                continue;
            };
            for property in other.declared {
                assert!(
                    schema.declares(property),
                    "case {:?}: {property:?} is a property of the type that the declared set \
                     does not carry",
                    schema.type_name
                );
            }
        }
    }
}
