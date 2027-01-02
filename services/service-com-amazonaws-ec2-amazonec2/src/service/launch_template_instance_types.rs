// SPDX-License-Identifier: CC0-1.0

//! Why this front door does NOT judge SOME of a launch template's launch parameters against
//! their own value sets at the boundary, and where those values are judged instead.
//!
//! Every other member of this model that names an instance type, a tenancy or a market is held
//! to its modelled value set by the dispatch-boundary constraint walk, and a value outside it
//! is refused in EC2's own words before any handler runs ([`super::parameter_refusals`]). Some
//! of the launch parameters a LAUNCH TEMPLATE holds are the exception, because a template is a
//! set of launch PARAMETERS rather than a launch: "the error codes and error messages that are
//! returned for the parameters or parameter combinations that are not valid when a new launch
//! template or new version of a launch template is created" (`ValidationWarning`) is the
//! channel such a parameter is answered on, and neither write binds an error for it — so the
//! write STORES THE VALUE AS THE REQUEST SENT IT, answers 200 and reports it back unchanged,
//! while the LAUNCH that tries to use it is what refuses it ([`crate::ops::run_instances`]).
//! The recorded traffic has EC2 serving exactly that: a version created with an
//! `InstanceMarketOptions.MarketType` of `Spot` against its declared catalog, reported back
//! with that very spelling, and a `Placement.Tenancy` outside its own catalog stored as given —
//! where the same tenancy on a LAUNCH is refused for that parameter's value. An instance type
//! outside the
//! published catalog is stored too and reported as a finding besides
//! ([`crate::state::launch_template_warning`]).
//!
//! WHICH members are read that way is recorded per member rather than assumed of launch data in
//! general: a metadata option outside its catalog is refused in EC2's own words on this very
//! shape (`tests/all/member_catalog_refusal_wording.rs` drives that over the wire), so the
//! exception is a list and not a rule about nesting.
//!
//! The exception is declared where the shapes are, as the `skip_validation` on
//! [`crate::ops::types::RequestLaunchTemplateData`] and on the two request shapes its option
//! sets target, which drops the constraint traits of those members and of nothing else. This
//! module holds no logic: it is where a reader of this front door finds the reason a refusal
//! that would otherwise be worded here is deliberately absent, and the test below pins BOTH
//! halves of it against the generated schemas, so a regenerated shape that lost the exception —
//! or one that started admitting a member the boundary still judges — fails here rather than
//! silently changing what this service refuses.

#[cfg(test)]
mod tests {
    use crate::ops::types::{
        CreateLaunchTemplateInput, CreateLaunchTemplateVersionInput,
        LaunchTemplateInstanceMarketOptionsRequest, LaunchTemplatePlacementRequest,
        RequestLaunchTemplateData, CREATE_LAUNCH_TEMPLATE_INPUT_SCHEMA,
        CREATE_LAUNCH_TEMPLATE_VERSION_INPUT_SCHEMA,
    };

    /// A type the published catalog does not hold, in the form a client sends one.
    const UNPUBLISHED_INSTANCE_TYPE: &str = "sim2real.invalid-type";

    /// A word outside the `Tenancy` catalog
    /// (`smithy_query(query="shape",shape="Tenancy")` declares `[default, dedicated, host]`).
    const UNDECLARED_TENANCY: &str = "sim2real";

    /// A word outside the `MarketType` catalog.
    const UNDECLARED_MARKET: &str = "sim2real";

    /// A value outside the `ShutdownBehavior` catalog
    /// (`smithy_query(query="shape",shape="ShutdownBehavior")` declares `[stop, terminate]`).
    const UNDECLARED_SHUTDOWN_BEHAVIOR: &str = "explode";

    /// A version description one character past the `@length` its member publishes (0..255):
    /// a member of the REQUEST rather than of the launch parameters, so the boundary still
    /// judges it.
    fn over_long_version_description() -> String {
        "d".repeat(256)
    }

    /// The launch parameters a row sends.
    fn launch_parameters(
        instance_type: Option<&str>,
        shutdown_behavior: Option<&str>,
        tenancy: Option<&str>,
        market_type: Option<&str>,
    ) -> RequestLaunchTemplateData {
        RequestLaunchTemplateData {
            image_id: Some("ami-0123456789abcdef0".to_string()),
            instance_type: instance_type.map(str::to_string),
            instance_initiated_shutdown_behavior: shutdown_behavior.map(str::to_string),
            placement: tenancy.map(|tenancy| LaunchTemplatePlacementRequest {
                tenancy: Some(tenancy.to_string()),
                ..LaunchTemplatePlacementRequest::default()
            }),
            instance_market_options: market_type.map(|market_type| {
                LaunchTemplateInstanceMarketOptionsRequest {
                    market_type: Some(market_type.to_string()),
                    ..LaunchTemplateInstanceMarketOptionsRequest::default()
                }
            }),
            ..RequestLaunchTemplateData::default()
        }
    }

    /// The members the boundary walk reports a violation on, for both writes: each write
    /// carries the same launch parameters, so the two can never be judged differently.
    fn refused_members(data: &RequestLaunchTemplateData) -> Vec<String> {
        refused_members_of(data, None)
    }

    /// [`refused_members`] with `version_description` on the REQUEST beside the parameters.
    fn refused_members_of(
        data: &RequestLaunchTemplateData,
        version_description: Option<String>,
    ) -> Vec<String> {
        let create = CreateLaunchTemplateInput {
            launch_template_name: "probe".to_string(),
            launch_template_data: data.clone(),
            version_description: version_description.clone(),
            ..CreateLaunchTemplateInput::default()
        };
        let version = CreateLaunchTemplateVersionInput {
            launch_template_name: Some("probe".to_string()),
            launch_template_data: data.clone(),
            version_description,
            ..CreateLaunchTemplateVersionInput::default()
        };
        let walk = |violations: Vec<::aws_smithy_schema_server::Violation>| -> Vec<String> {
            violations
                .into_iter()
                .map(|violation| violation.path)
                .collect()
        };
        let created = walk(::aws_smithy_schema_server::constraints::validate(
            &create,
            CREATE_LAUNCH_TEMPLATE_INPUT_SCHEMA,
        ));
        let versioned = walk(::aws_smithy_schema_server::constraints::validate(
            &version,
            CREATE_LAUNCH_TEMPLATE_VERSION_INPUT_SCHEMA,
        ));
        assert_eq!(
            created, versioned,
            "both launch-template writes carry the same launch parameters, so the boundary \
             must report the same members: got {created:?} from the create and {versioned:?} \
             from the version"
        );
        created
    }

    /// One row: the case, and the launch parameters it sends — the instance type, the shutdown
    /// behaviour, the placement tenancy and the market type, each stated or left out.
    struct Row {
        case: &'static str,
        instance_type: Option<&'static str>,
        shutdown_behavior: Option<&'static str>,
        tenancy: Option<&'static str>,
        market_type: Option<&'static str>,
    }

    /// A row that states only the members it names.
    fn row(case: &'static str) -> Row {
        Row {
            case,
            instance_type: None,
            shutdown_behavior: None,
            tenancy: None,
            market_type: None,
        }
    }

    /// The boundary leaves the launch parameters this service stores AS SENT alone, at any
    /// depth of the parameters.
    #[test]
    fn the_parameters_stored_as_sent_are_not_judged_at_the_boundary() {
        let rows: &[Row] = &[
            Row {
                instance_type: Some("t3.micro"),
                shutdown_behavior: Some("stop"),
                tenancy: Some("default"),
                market_type: Some("spot"),
                ..row("every declared value")
            },
            Row {
                instance_type: Some(UNPUBLISHED_INSTANCE_TYPE),
                ..row("a type the catalog does not hold")
            },
            Row {
                instance_type: Some("T3.MICRO"),
                ..row("a published type in another case")
            },
            row("no launch parameter of a value set at all"),
            Row {
                // The recorded case of a nested option set.
                market_type: Some(UNDECLARED_MARKET),
                ..row("a market type outside its catalog, two structures deep")
            },
            Row {
                market_type: Some("Spot"),
                ..row("a declared market type in another case")
            },
            Row {
                // The other recorded case: a tenancy AWS stores as given.
                tenancy: Some(UNDECLARED_TENANCY),
                ..row("a placement tenancy outside its catalog")
            },
            Row {
                instance_type: Some(UNPUBLISHED_INSTANCE_TYPE),
                tenancy: Some(UNDECLARED_TENANCY),
                market_type: Some(UNDECLARED_MARKET),
                ..row("every one of them outside its catalog at once")
            },
        ];

        for Row {
            case,
            instance_type,
            shutdown_behavior,
            tenancy,
            market_type,
        } in rows
        {
            let members = refused_members(&launch_parameters(
                *instance_type,
                *shutdown_behavior,
                *tenancy,
                *market_type,
            ));
            assert!(
                members.is_empty(),
                "case {case:?}: these launch parameters are stored as sent and judged by the \
                 launch, never refused at the boundary, got the violations {members:?}"
            );
        }
    }

    /// The other half: a launch parameter this service has no record of EC2 storing as sent is
    /// still judged at the boundary, so the exception is a LIST of members rather than a rule
    /// about launch template data in general.
    #[test]
    fn a_launch_parameter_outside_the_exception_is_still_judged_at_the_boundary() {
        let rows: &[Row] = &[
            Row {
                shutdown_behavior: Some(UNDECLARED_SHUTDOWN_BEHAVIOR),
                ..row("a shutdown behaviour outside its catalog")
            },
            Row {
                instance_type: Some(UNPUBLISHED_INSTANCE_TYPE),
                shutdown_behavior: Some(UNDECLARED_SHUTDOWN_BEHAVIOR),
                ..row("that behaviour beside a type the catalog does not hold")
            },
            Row {
                shutdown_behavior: Some(UNDECLARED_SHUTDOWN_BEHAVIOR),
                market_type: Some(UNDECLARED_MARKET),
                ..row("that behaviour beside a market type stored as sent")
            },
        ];

        for Row {
            case,
            instance_type,
            shutdown_behavior,
            tenancy,
            market_type,
        } in rows
        {
            let members = refused_members(&launch_parameters(
                *instance_type,
                *shutdown_behavior,
                *tenancy,
                *market_type,
            ));
            assert!(
                members.iter().any(|member| member
                    .rsplit('.')
                    .next()
                    .is_some_and(|last| last
                        .eq_ignore_ascii_case("instanceInitiatedShutdownBehavior"))),
                "case {case:?}: the boundary still judges a launch parameter outside the \
                 exception, got the violations {members:?}"
            );
        }
    }

    /// The other half: a member of the same REQUEST that is not one of the launch parameters
    /// is still judged at the boundary, so the exception is about the value sets a LAUNCH
    /// resolves rather than about these two writes in general.
    #[test]
    fn a_member_of_the_request_itself_is_still_judged_at_the_boundary() {
        let data = launch_parameters(Some("t3.micro"), None, None, None);
        let members = refused_members_of(&data, Some(over_long_version_description()));
        assert!(
            members
                .iter()
                .any(|member| member.eq_ignore_ascii_case("versionDescription")),
            "the boundary still judges the request's own members, got the violations \
             {members:?}"
        );
    }
}
