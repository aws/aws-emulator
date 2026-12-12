// SPDX-License-Identifier: CC0-1.0

//! Which stack RESOURCE the Auto Scaling group's own options are reported on, and
//! how an option a request SET is attributed, over this service's awsQuery surface.
//!
//! RULE under test, one rule in two halves:
//!
//! * an option that configures ONE named resource of the Amazon CloudFormation
//!   stack Elastic Beanstalk builds for an environment is reported bound to that
//!   resource — `ResourceName` carries its logical id, in the settings list and in
//!   the per-option detail alike. The UPDATE POLICY an Auto Scaling group is rolled
//!   through a configuration change under is an attribute OF that group rather than
//!   a resource of its own, so every option of
//!   `aws:autoscaling:updatepolicy:rollingupdate` configures the group, exactly as
//!   the options of `aws:autoscaling:asg` beside it do; a namespace that configures
//!   the environment as a whole or its deployment binds to nothing.
//! * `OptionSource` is the `{Identifier, Origin}` structure naming the LAYER the
//!   value in force came from: the service for a default the platform version
//!   defines, and the API for a setting a request wrote onto a running
//!   environment — under the namespace and option name that request named, whether
//!   or not the published catalog defines it.
//!
//! So a client reading a configuration set can address a resource-scoped option
//! (it has the resource to send back) and can tell the settings it owns from the
//! platform's defaults.
//!
//! RECORDED BEHAVIOUR, not modelled: `ConfigurationOptionSetting$ResourceName` is
//! modelled ("a unique resource name for the configuration option setting") but
//! WHICH resource each option binds to is not, and neither `OptionSettingDetails`
//! nor `OptionSource` is in the model at all. The table therefore states the
//! bindings here rather than reading them from the service, so a service that binds
//! an option to another resource fails these tests.
//!
//! The rows span what the rule generalises over: a namespace whose whole option set
//! configures one resource and one that configures none; options with a documented
//! default, without one, and with a value a request set; and the value types the
//! catalog publishes (a boolean, a selection, a duration, a count). Every option of
//! the two Auto Scaling namespaces is a row, so an option added to either without a
//! binding fails here. Both kinds of configuration set are read — a saved template
//! and a running environment's configuration — because the binding belongs to the
//! OPTION, not to the operation that reported it.
//!
//! The HTTP harness is `all/lifecycle.rs`'s, the option encoders and the settings
//! reader are `all/configuration_templates.rs`'s, the detail reader is
//! `all/effective_configuration_option_set.rs`'s and the catalog reader is
//! `all/configuration_options.rs`'s, so nothing here reaches into the store and no
//! second copy of any of them can drift.

use crate::configuration_options::reported_options as option_descriptions;
use crate::configuration_templates::{
    as_params, created, option_params, published_stack_of_category,
    reported_options as reported_settings,
};
use crate::effective_configuration_option_set::{only_set, reported_details, ReportedSource};
use crate::lifecycle::{Answer, Emulator};
use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application every configuration set below belongs to.
const APPLICATION: &str = "asg-binding-app";

/// The Auto Scaling group's own namespace.
const ASG: &str = "aws:autoscaling:asg";
/// The namespace of the update policy that group is rolled through a configuration
/// change under.
const ROLLING_UPDATE: &str = "aws:autoscaling:updatepolicy:rollingupdate";
/// The logical id Elastic Beanstalk's environment stack gives that group.
const GROUP: &str = "AWSEBAutoScalingGroup";

/// The namespace of the environment properties an application reads — options the
/// CALLER names, which the published catalog therefore does not define.
const APP_ENV: &str = "aws:elasticbeanstalk:application:environment";

/// One row: the option, the logical id of the stack resource it configures (the
/// empty string where it configures none), and whether the published catalog
/// defines a `DefaultValue` for it — which is what decides whether a value is in
/// force for it before anybody writes one.
struct BindingRow {
    namespace: &'static str,
    option_name: &'static str,
    resource: &'static str,
    defaulted: bool,
}

/// Every option of the two Auto Scaling namespaces, plus the contrast rows: one
/// option of a namespace bound to another resource of the stack, one bound to no
/// single resource, and one of a namespace whose options the caller names.
///
/// SOURCE for the option names and for which of them the platform defaults:
/// Elastic Beanstalk's published configuration-option reference ("General options
/// for all environments"), the same reference the catalog this service publishes
/// draws them from — the assertion below checks each row against that catalog, so
/// a row naming an option no platform version defines fails rather than passing
/// unnoticed.
const BINDINGS: &[BindingRow] = &[
    // aws:autoscaling:asg — the group itself.
    BindingRow {
        namespace: ASG,
        option_name: "Availability Zones",
        resource: GROUP,
        defaulted: true,
    },
    BindingRow {
        namespace: ASG,
        option_name: "Cooldown",
        resource: GROUP,
        defaulted: true,
    },
    BindingRow {
        namespace: ASG,
        option_name: "Custom Availability Zones",
        resource: GROUP,
        defaulted: false,
    },
    // A boolean option of that namespace, which the issue this suite was written
    // for found missing from the catalog altogether.
    BindingRow {
        namespace: ASG,
        option_name: "EnableCapacityRebalancing",
        resource: GROUP,
        defaulted: true,
    },
    BindingRow {
        namespace: ASG,
        option_name: "MaxSize",
        resource: GROUP,
        defaulted: true,
    },
    BindingRow {
        namespace: ASG,
        option_name: "MinSize",
        resource: GROUP,
        defaulted: true,
    },
    // aws:autoscaling:updatepolicy:rollingupdate — the policy that group is rolled
    // under, which configures the same group.
    BindingRow {
        namespace: ROLLING_UPDATE,
        option_name: "MaxBatchSize",
        resource: GROUP,
        defaulted: false,
    },
    BindingRow {
        namespace: ROLLING_UPDATE,
        option_name: "MinInstancesInService",
        resource: GROUP,
        defaulted: false,
    },
    BindingRow {
        namespace: ROLLING_UPDATE,
        option_name: "PauseTime",
        resource: GROUP,
        defaulted: false,
    },
    BindingRow {
        namespace: ROLLING_UPDATE,
        option_name: "RollingUpdateEnabled",
        resource: GROUP,
        defaulted: true,
    },
    BindingRow {
        namespace: ROLLING_UPDATE,
        option_name: "RollingUpdateType",
        resource: GROUP,
        defaulted: true,
    },
    BindingRow {
        namespace: ROLLING_UPDATE,
        option_name: "Timeout",
        resource: GROUP,
        defaulted: true,
    },
    // The contrast: another resource of the same stack, and a namespace that
    // configures the deployment rather than one named resource.
    BindingRow {
        namespace: "aws:elb:healthcheck",
        option_name: "Interval",
        resource: "AWSEBLoadBalancer",
        defaulted: true,
    },
    BindingRow {
        namespace: "aws:elasticbeanstalk:command",
        option_name: "BatchSize",
        resource: "",
        defaulted: true,
    },
];

/// The settings each configuration set below is created with: one option of the
/// group, one of its update policy, and one environment property the published
/// catalog does not define — all three written WITHOUT a `ResourceName`, so the
/// binding a read reports is the option's own rather than something the caller sent.
const WRITTEN: &[(&str, &str, &str, &str)] = &[
    (ASG, "MinSize", "2", ""),
    (ROLLING_UPDATE, "PauseTime", "PT1M", ""),
    (APP_ENV, "SPRING_PROFILES_ACTIVE", "staging", ""),
];

/// Which kind of configuration set a case reads, with the action that creates one
/// and the member that names it on the create and on the read.
#[derive(Clone, Copy)]
enum SetKind {
    /// A saved configuration: `CreateConfigurationTemplate`.
    Template,
    /// The configuration of a running environment: `CreateEnvironment`.
    Environment,
}

impl SetKind {
    fn request(self) -> (&'static str, &'static str) {
        match self {
            Self::Template => ("CreateConfigurationTemplate", "TemplateName"),
            Self::Environment => ("CreateEnvironment", "EnvironmentName"),
        }
    }

    /// The layer a setting this kind of set HOLDS was contributed by, as its
    /// `OptionSource` names it: a saved configuration is identified by its own
    /// name, and a request writing onto a running environment is the API.
    fn source(self, name: &str) -> ReportedSource {
        match self {
            Self::Template => ReportedSource::Named(
                name.to_string(),
                eb::state::OPTION_SOURCE_SAVED_CONFIG.to_string(),
            ),
            Self::Environment => ReportedSource::Named(
                eb::state::OPTION_SOURCE_API.to_string(),
                eb::state::OPTION_SOURCE_API.to_string(),
            ),
        }
    }
}

/// Create the configuration set `name` of kind `kind` with [`WRITTEN`] on it, read
/// it back, and answer the one configuration-settings description the read carries.
async fn configuration_set(
    emulator: &Emulator,
    kind: SetKind,
    name: &str,
    case: &str,
) -> Answer {
    let stack = published_stack_of_category("Python").name();
    let (action, identifier) = kind.request();
    let mut params: Vec<(String, String)> = vec![
        ("ApplicationName".to_string(), APPLICATION.to_string()),
        (identifier.to_string(), name.to_string()),
        ("SolutionStackName".to_string(), stack),
    ];
    params.extend(option_params(WRITTEN));
    created(emulator, action, &as_params(&params)).await;
    let read = created(
        emulator,
        "DescribeConfigurationSettings",
        &[("ApplicationName", APPLICATION), (identifier, name)],
    )
    .await;
    only_set(&read, case)
}

/// The catalog that platform version publishes, as
/// `DescribeConfigurationOptions` reports it: `(Namespace, Name)` with the
/// `DefaultValue` each carries.
async fn published_catalog(emulator: &Emulator, case: &str) -> Vec<(String, String, bool)> {
    let answer = created(
        emulator,
        "DescribeConfigurationOptions",
        &[
            ("ApplicationName", APPLICATION),
            ("TemplateName", "binding-template"),
        ],
    )
    .await;
    let catalog: Vec<(String, String, bool)> = option_descriptions(&answer)
        .into_iter()
        .map(|option| (option.namespace, option.name, option.default_value.is_some()))
        .collect();
    assert!(
        !catalog.is_empty(),
        "case {case:?}: expected the platform version's published options, got {}",
        answer.body
    );
    catalog
}

/// RULE: every option of the Auto Scaling group and of its update policy is
/// reported on the group, in the settings list and in the per-option detail alike;
/// an option of a namespace that configures no single resource of the stack carries
/// none; and each row's `OptionSource` names the layer its value came from.
#[tokio::test]
async fn the_groups_own_options_and_its_update_policys_are_reported_on_the_group() {
    let emulator = Emulator::new();
    created(
        &emulator,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;

    // The template is created first, so the catalog read below names a stored
    // configuration set of this application.
    let sets = [
        (SetKind::Template, "binding-template", "a saved template"),
        (
            SetKind::Environment,
            "binding-env",
            "a running environment's configuration",
        ),
    ];
    let mut read_sets: Vec<(SetKind, &str, &str, Answer)> = Vec::new();
    for (kind, name, case) in sets {
        let set = configuration_set(&emulator, kind, name, case).await;
        read_sets.push((kind, name, case, set));
    }
    let catalog = published_catalog(&emulator, "the published catalog").await;

    for (kind, name, case, set) in &read_sets {
        let settings = reported_settings(set);
        let details = reported_details(set);
        for row in BINDINGS {
            // The row names an option this platform version really defines, with
            // the default the catalog publishes for it: a row that drifted from
            // the published reference fails here rather than silently asserting
            // about an option nothing defines.
            let described = catalog
                .iter()
                .find(|(namespace, name, _)| {
                    (namespace.as_str(), name.as_str()) == (row.namespace, row.option_name)
                })
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected the catalog to publish {}/{}",
                        row.namespace, row.option_name
                    )
                });
            assert_eq!(
                described.2, row.defaulted,
                "case {case:?}: expected {}/{} to {} a published default",
                row.namespace,
                row.option_name,
                if row.defaulted { "carry" } else { "carry no" }
            );

            // The settings list reports it on the resource it configures …
            let reported = settings
                .iter()
                .find(|(namespace, option_name, _, _)| {
                    (namespace.as_str(), option_name.as_str())
                        == (row.namespace, row.option_name)
                })
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected {}/{} in the resolved set, got {}",
                        row.namespace, row.option_name, set.body
                    )
                });
            assert_eq!(
                reported.3, row.resource,
                "case {case:?}: expected {}/{} set on {:?}, got {:?}",
                row.namespace, row.option_name, row.resource, reported.3
            );
            // … and so does the per-option detail, which is the same option.
            let detailed = details
                .iter()
                .find(|((namespace, option_name, _), _)| {
                    (namespace.as_str(), option_name.as_str())
                        == (row.namespace, row.option_name)
                })
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected a detail for {}/{}, got {}",
                        row.namespace, row.option_name, set.body
                    )
                });
            assert_eq!(
                detailed.0 .2, row.resource,
                "case {case:?}: expected the detail of {}/{} on {:?}, got {:?}",
                row.namespace, row.option_name, row.resource, detailed.0 .2
            );

            // And WHERE its value came from: this set's own layer for a setting it
            // holds, the service for a default the platform version defines, and
            // nothing at all for an option no layer has put a value behind.
            let written = WRITTEN
                .iter()
                .any(|(namespace, option_name, _, _)| {
                    (*namespace, *option_name) == (row.namespace, row.option_name)
                });
            let expected = if written {
                kind.source(name)
            } else if row.defaulted {
                ReportedSource::Named(
                    eb::state::OPTION_SOURCE_SERVICE.to_string(),
                    eb::state::OPTION_SOURCE_SERVICE.to_string(),
                )
            } else {
                ReportedSource::NamesNothing
            };
            assert_eq!(
                detailed.1, expected,
                "case {case:?}: expected {}/{} attributed to {expected:?}, got {:?}",
                row.namespace, row.option_name, detailed.1
            );
        }

        // The second half, on the settings the request itself wrote: each is read
        // back under the namespace and option name it was sent with — including one
        // the published catalog does not define — at its own value, and attributed
        // to this set's layer.
        for (namespace, option_name, value, _) in WRITTEN {
            let reported = settings
                .iter()
                .find(|(reported_namespace, reported_name, _, _)| {
                    (reported_namespace.as_str(), reported_name.as_str())
                        == (*namespace, *option_name)
                })
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected the written {namespace}/{option_name} in the \
                         set, got {}",
                        set.body
                    )
                });
            assert_eq!(
                reported.2, *value,
                "case {case:?}: expected {namespace}/{option_name} in force at {value:?}, got \
                 {:?}",
                reported.2
            );
            let source = details
                .iter()
                .find(|((reported_namespace, reported_name, _), _)| {
                    (reported_namespace.as_str(), reported_name.as_str())
                        == (*namespace, *option_name)
                })
                .map(|(_, source)| source.clone());
            assert_eq!(
                source.as_ref(),
                Some(&kind.source(name)),
                "case {case:?}: expected {namespace}/{option_name} attributed to the layer this \
                 set holds it in, got {source:?}"
            );
        }
    }
}
