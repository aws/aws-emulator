// SPDX-License-Identifier: CC0-1.0

//! How this service words the refusals the FRAMEWORK gives for the rules the MODEL declares —
//! an absent `@required` member, a value outside a declared enum catalog or `@range` — in EC2's
//! own vocabulary.
//!
//! EC2 declares no error SHAPES at all (`smithy_query(query="operation", …)` reports
//! `errors: []` for every operation), so the ec2Query `<Code>` is the whole contract a client
//! can branch on: the framework's own model-constraint codes are not part of that vocabulary
//! and no EC2 client error handler matches them. What this module answers is therefore EC2's
//! code and EC2's sentence for the refusal CLASS, and the class is read off the violation the
//! constraint walk reports — never off the operation that happened to carry it, except where
//! EC2's own wording for one differs and was recorded ([`crate::state::is_modelled_catalog`]
//! and [`crate::state::RECORDED_PAGE_SIZE_WORDINGS`] record both rules).
//!
//! A refusal class whose EC2 wording this service has not recorded answers `None`, which keeps
//! the framework's own code and its request-built clause rather than inventing a second dialect
//! for a parameter whose EC2 words are not known. The one class this service states the CODE for
//! throughout is a value outside a declared enum catalog: EC2 answers every one of those with the
//! parameter-value code its clients branch on, so that code is stated for the class and only the
//! sentence is left to the parameter.
//!
//! ## The input shape the refusal belongs to
//!
//! Two of EC2's sentences differ by the OPERATION and not by the value — the page-size ceiling
//! is one — and the framework hands `override_refusal` the violations alone. The input shape
//! being read is therefore held here for the span of the request walk, put there by the one
//! place this service reads a request ([`Ec2QueryEnvelope::deserialize_input`]) and read back
//! by the wording below.

use std::cell::RefCell;

use super::*;

thread_local! {
    /// The INPUT SHAPE whose request this thread is reading, as the model names it
    /// (`DescribeSubnetsRequest`) — the key EC2's per-operation wordings are recorded under,
    /// and the same key a member read without regard to case is recorded under
    /// (`crate::state::CASE_INSENSITIVE_MEMBERS`).
    ///
    /// # The invariant this rests on
    ///
    /// The two sides of it are ONE poll apart and nothing is awaited between them: the
    /// framework's sequence reads the request through [`Ec2QueryEnvelope::deserialize_input`],
    /// walks the value it built against the model's rules, and asks the service to word any
    /// violation it found, all without yielding
    /// (`smithy_server_runtime::run_operation_http`). So the shape read back here is the shape
    /// of the request being refused.
    ///
    /// Nothing is left to be quietly wrong if that ever stops holding: the run about to serve a
    /// call CLEARS the slot ([`forget_input_being_read`]) before anything is dispatched, and an
    /// empty slot words the refusal the way every operation whose own wording is not recorded
    /// is worded — never with another request's shape.
    static INPUT_BEING_READ: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Hold `input_shape` as the input this thread is reading.
pub fn reading_input(input_shape: &str) {
    INPUT_BEING_READ.with(|slot| *slot.borrow_mut() = Some(input_shape.to_string()));
}

/// Forget whatever input shape this thread may still hold, before a call is served.
pub fn forget_input_being_read() {
    INPUT_BEING_READ.with(|slot| *slot.borrow_mut() = None);
}

/// The input shape this thread is reading, if it has read one.
fn input_being_read() -> Option<String> {
    INPUT_BEING_READ.with(|slot| slot.borrow().clone())
}

/// EC2's own code and sentence for the refusal `violations` describe, or `None` when none of
/// them is a refusal this service has EC2's wording for.
///
/// EC2 reports ONE parameter at a time, and the one it reports is the FIRST it read: a value
/// outside the catalog a member it holds ahead of the `DryRun` probe publishes
/// ([`read_ahead_of_the_dry_run_probe`]) is therefore answered in front of every other violation
/// of the same request. After that, a request that failed several constraints is refused with the
/// first parameter this service can state — except for the one refusal that is about a LIST of
/// values rather than about one value, which answers for every entry at fault
/// ([`nonexistent_instance_types`]) and is therefore asked first.
pub(super) fn ec2_refusal(violations: &[aws_smithy_schema_server::Violation]) -> Option<Refused> {
    violations
        .iter()
        .filter(|violation| read_ahead_of_the_dry_run_probe(violation))
        .find_map(ec2_value_refusal)
        .or_else(|| refusal_worded_for_the_parameter(violations))
        .or_else(|| {
            violations
                .iter()
                .find_map(catalog_value_refused_as_a_parameter_value)
        })
}

/// Whether `violation` is about a value outside the catalog one of the MEMBERS EC2 is recorded
/// reading ahead of the `DryRun` probe publishes
/// ([`crate::state::catalog_read_ahead_of_the_dry_run_probe`]).
///
/// The member is named by the path the walk reports together with the value set it failed, the
/// way every catalog-keyed refusal of this service is keyed
/// ([`crate::state::catalog_member_name`]) — so one member is read the same way wherever the
/// input carries it, and nothing here keys on the operation that carried the value.
pub(super) fn read_ahead_of_the_dry_run_probe(
    violation: &aws_smithy_schema_server::Violation,
) -> bool {
    let aws_smithy_schema_server::ViolationKind::EnumValue(allowed) = &violation.kind else {
        return false;
    };
    let published: Vec<&str> = allowed.iter().map(String::as_str).collect();
    crate::state::catalog_read_ahead_of_the_dry_run_probe(
        &crate::state::catalog_member_name(&violation.path),
        &published,
    )
}

/// EC2's own code and sentence for the refusal `violations` describe, where this service has
/// recorded them FOR THE PARAMETER ITSELF, or `None` when none of them is such a refusal.
///
/// The half of [`ec2_refusal`] that says whether this service reads the value at fault for
/// itself: a parameter whose refusal EC2 was recorded wording is one the service validates, which
/// is why its refusal also stands in front of the `DryRun` verdict ([`super::dry_run`]). A value
/// held only to the rule the MODEL declares is not, however the CLASS of its refusal is coded.
pub(super) fn refusal_worded_for_the_parameter(
    violations: &[aws_smithy_schema_server::Violation],
) -> Option<Refused> {
    nonexistent_instance_types(violations).or_else(|| violations.iter().find_map(ec2_value_refusal))
}

/// EC2's own `InvalidParameterValue` over AWS's own validation clause, for a value outside a
/// catalog the model declares whose PARAMETER has no recorded sentence of its own — or `None`
/// for any other refusal.
///
/// EC2 declares no error shapes at all, and the code it answers a value its catalog does not hold
/// with is the parameter-value one its clients branch on: never the framework's model-constraint
/// code, which is no EC2 error code and which no EC2 client's error handling matches. The refusal
/// CLASS is one — a parameter carrying a word the service does not take — so the code is stated
/// for the class, while the SENTENCE stays AWS's own clause for the value
/// (`aws_smithy_schema_server::envelope`, which names the member, the value the request sent and
/// the value set it failed): that clause IS what AWS answers for the parameters whose own sentence
/// is not recorded, so nothing of one run's request is written here. The clause is built from this
/// violation alone, because EC2 reports one parameter at a time.
fn catalog_value_refused_as_a_parameter_value(
    violation: &aws_smithy_schema_server::Violation,
) -> Option<Refused> {
    matches!(
        violation.kind,
        aws_smithy_schema_server::ViolationKind::EnumValue(_)
    )
    .then(|| Refused {
        code: crate::state::INVALID_PARAMETER_VALUE.to_string(),
        message: aws_smithy_schema_server::envelope(::std::slice::from_ref(violation))
            .unwrap_or_default(),
    })
}

/// EC2's `InvalidInstanceType` for a request that asked the catalog about instance types it
/// does not hold, or `None` when no violation reports one.
///
/// A member that names instance types for a report whose SUBJECT is the catalog is asking the
/// catalog ABOUT those types, so a name the catalog does not hold is a type that does not
/// exist — which EC2 answers with its own `InvalidInstanceType`, naming every type the request
/// asked about that does not exist ([`crate::state::nonexistent_instance_types_message`]). A
/// member that names types to NARROW a report of something else, or the type a resource is
/// PLACED as, is a different refusal: there the type is the value of a parameter, and EC2
/// answers `InvalidParameterValue` for it ([`ec2_value_refusal`]).
///
/// The two are told apart by the member the constraint walk reports — the LIST of types a
/// report covers ([`crate::state::INSTANCE_TYPES_ELEMENT_PATH_PREFIX`]) against the single type
/// every create carries — and by the input being read, which says whether the catalog is what
/// the operation reports on ([`crate::state::INSTANCE_TYPE_CATALOG_LOOKUP_INPUT_SHAPES`]). Each
/// entry is reported in the order the request named it, because the lookup was of a list.
fn nonexistent_instance_types(
    violations: &[aws_smithy_schema_server::Violation],
) -> Option<Refused> {
    use aws_smithy_schema_server::ViolationKind;

    let input_shape = input_being_read()?;
    if !crate::state::INSTANCE_TYPE_CATALOG_LOOKUP_INPUT_SHAPES.contains(&input_shape.as_str()) {
        return None;
    }
    let unknown: Vec<String> = violations
        .iter()
        .filter(|violation| {
            violation
                .path
                .starts_with(crate::state::INSTANCE_TYPES_ELEMENT_PATH_PREFIX)
                && matches!(&violation.kind,
                    ViolationKind::EnumValue(allowed)
                        if crate::state::is_instance_type_catalog(allowed))
        })
        // Already elided to the framework's `MAX_ECHOED_VALUE`, and the list itself is bounded
        // by the member's own `@length`, so naming them cannot amplify a request into an
        // arbitrarily long response.
        .map(|violation| violation.value.clone().unwrap_or_default())
        .collect();
    if unknown.is_empty() {
        return None;
    }
    Some(Refused {
        code: crate::state::INVALID_INSTANCE_TYPE.to_string(),
        message: crate::state::nonexistent_instance_types_message(&unknown),
    })
}

/// EC2's own code and sentence for a value this service knows how EC2 refuses, or `None`
/// when the refusal has no recorded EC2 wording.
///
/// EC2 words a refused value per parameter TYPE rather than as a validation clause —
/// "`<value>` is not a valid value for RoleType. Specify either odcr-owner or
/// unused-reservation-billing-owner." for a value outside the `CallerRole` catalog. The
/// wording lives with the type it belongs to ([`crate::state::caller_role_refusal_message`]),
/// keyed on the value set the constraint walk reports, so every operation that carries that
/// member is refused in the same words and nothing here keys on an operation or a request's
/// shape. A type whose EC2 wording this service has not recorded answers `None` and keeps
/// the framework's own clause.
///
/// A value outside the catalog ONE member publishes is answered first, from the one place both
/// sides of dispatch read EC2's code and sentence for that parameter
/// ([`crate::state::member_catalog_refusal`]): there the parameter is named by the member the
/// walk reports TOGETHER WITH the value set it failed, because several unrelated members of
/// this model publish the same words. The catalogs below are the ones named by their value set
/// alone.
///
/// A value outside the burstable `UnlimitedSupportedInstanceFamily` catalog is the second
/// catalog this service has EC2's wording for: EC2 answers its own `InvalidInstanceFamily`
/// with the sentence it words for that parameter type
/// ([`crate::state::instance_family_refusal_message`]), keyed on that catalog the same way.
///
/// A `Mode` outside the per-VPC `VpcEncryptionControlMode` catalog is the third: EC2 answers
/// its own `InvalidParameterValue` with the sentence
/// [`crate::ops::create_vpc_encryption_control::vpc_encryption_controls::vpc_encryption_control_mode_refusal_message`]
/// words, which is also what that operation's own backstop answers with.
///
/// A value outside the `InstanceType` catalog is the fourth, and the one every member of this
/// model that names the type an instance is PLACED as carries: EC2 answers its own
/// `InvalidParameterValue` naming the value and the member that refused it
/// ([`crate::state::instance_type_refusal_message`]), keyed on that catalog the same way — so
/// a launch, a Spot Instance request, a Spot Fleet pool and a launch template's own data are
/// each refused an unpublished type identically.
///
/// A network service outside the `TrafficMirrorNetworkService` catalog is the next: EC2 answers
/// its own `InvalidParameterValue` naming the value it could not read
/// ([`crate::state::traffic_mirror_network_service_refusal_message`]), which is the sentence the
/// handler that resolves those members answers with, so the two cannot disagree.
///
/// A value outside one of the catalogs a network-performance metric SUBSCRIPTION names itself
/// by — its metric or its statistic — is refused by the request-parameter layer that surface
/// validates its members through: EC2's own `InvalidParameter`
/// ([`crate::state::is_subscription_parameter_catalog`]) with that layer's own sentence for a
/// value outside a published value set ([`crate::state::unpublished_enum_value_message`]),
/// so a client branching on EC2's parameter-error codes matches the refusal and the handler
/// that resolves the same member answers it identically.
///
/// A value outside the `IpamPolicyResourceType` catalog an IPAM policy's allocation rules are
/// stated for is EC2's own `InvalidParameterValue` in the sentence it words for that parameter
/// type ([`crate::state::ipam_policy_resource_type_refusal_message`]), keyed on that catalog
/// the same way ([`crate::state::is_ipam_policy_resource_type_catalog`]) — so the boundary and
/// the handler that resolves the member answer one code and one wording for it.
///
/// An account outside the `PayerResponsibilityType` catalog a VPC endpoint's usage is charged
/// to is the next: EC2 answers its own `InvalidParameter` — the code for a parameter error,
/// rather than the framework's model-constraint code — with the sentence it words for that
/// parameter type ([`crate::state::invalid_payer_responsibility_message`]), keyed on that
/// catalog the same way ([`crate::state::is_payer_responsibility_type_catalog`]).
///
/// A location type outside the `LocationType` catalog is the next: EC2 answers its own
/// `InvalidParameterValue` with the sentence it words for that parameter type
/// ([`crate::state::location_type_refusal_message`]), which states the location types the
/// model publishes in the order AWS offers them, keyed on that catalog the same way.
///
/// An endpoint type outside the `VpcEndpointType` catalog is the one refusal of this class
/// EC2 answers a CODE OF ITS OWN for ([`crate::state::INVALID_VPC_ENDPOINT_TYPE`]), over the
/// sentence it words for that parameter type
/// ([`crate::state::unrecognized_vpc_endpoint_type_message`]).
///
/// A tag specification naming a resource type EC2 cannot read as one is refused by the
/// request-parameter layer that reads it: EC2's own `InvalidParameter` with the sentence that
/// layer words about the OPERATION the request named
/// ([`crate::state::untaggable_resource_type_message`]), keyed on the `ResourceType` catalog
/// the same way — every member of this model that targets it naming the resource kind a tag
/// specification tags.
///
/// A value outside one of the catalogs that name the TYPE or the FORMAT a key pair is minted
/// in ([`crate::state::is_key_pair_parameter_catalog`]) is the one catalog refusal where only
/// the CODE is this service's: EC2 answers its `InvalidParameterValue` over AWS's own
/// validation clause for the value, which the framework builds from the violation.
///
/// A `MaxResults` below the smallest page the operation publishes is the other refusal this
/// service states: EC2 answers its own code and sentence for it, naming the value and the
/// bound ([`crate::state::max_results_refusal`]). It is keyed on the member the constraint
/// walk reports, on the bound it failed and on the value it carried — a positive page size
/// the operation will not page with is the code recorded for that operation
/// ([`crate::state::recorded_page_size_code`]) or `InvalidMaxResults`, a value that is no
/// page size at all is `InvalidParameter` — so every paged operation of this service answers
/// one code and one wording for each of the two, the minimum coming from the violation rather
/// than from a number written here.
///
/// A `MaxResults` ABOVE the largest page it publishes is that refusal's other half: a page
/// size is a parameter whose value EC2 cannot use, which it answers `InvalidParameterValue`
/// for, naming the value, the parameter and the ceiling
/// ([`crate::state::max_results_above_maximum_message`]). The ceiling comes from the
/// violation — the member's own `@range` — and only the two words EC2 was recorded varying
/// per operation come from the input shape being read.
///
/// A value outside the `@range` a member publishes is the last refusal this service states,
/// and the one that is keyed to the OPERATION rather than to the value: the surfaces recorded
/// answering EC2's own `InvalidRequest` for it
/// ([`crate::state::RANGE_REFUSED_AS_INVALID_REQUEST_INPUT_SHAPES`]) answer that code over
/// AWS's own validation clause for the value, which the framework builds from the violation.
/// Every other operation keeps the framework's own refusal whole, exactly as the page sizes
/// keep theirs.
///
/// The COMPLETION DURATION a time-based snapshot copy is asked for is the one member whose
/// `@range` EC2 states for the PARAMETER: its range and the increment the duration has to be a
/// whole number of are one rule to a caller, answered in one sentence
/// ([`crate::state::completion_duration_refusal_message`]) under the parameter-value code — the
/// same answer the handler that reads the increment gives, keyed on the member the walk reports.
///
/// An absent `@required` member is the one refusal here that is about no value at all: EC2
/// answers its own `MissingParameter` in the sentence the validator of that operation's SURFACE
/// words ([`crate::state::absent_required_member_message`]) — the core parameter validator's
/// `The request must contain the parameter <parameter>` for the surfaces of the original EC2 and
/// VPC objects, the later surfaces' `The request must include the <Member> parameter. Add the
/// required parameter and retry the request.` otherwise, and a required filter list's own
/// non-empty sentence for a member that selects what the operation reports. That is the sentence
/// this service's handlers answer for a member they resolve as absent themselves, so a caller
/// reads one code and one wording whichever side of dispatch found the absence.
///
/// A launch template NAME outside the rule the modelled `LaunchTemplateName` publishes — its
/// `@length` or its `@pattern`, which EC2 states to a caller as one rule — is EC2's own
/// `InvalidLaunchTemplateName.MalformedException` with the one sentence that states that whole
/// rule ([`crate::state::INVALID_LAUNCH_TEMPLATE_NAME_MALFORMED_MESSAGE`]), keyed on the member
/// the walk reports ([`crate::state::is_launch_template_name_member`]) so every operation that
/// names a template by name is refused in the same words — the same answer the create whose name
/// member carries no modelled constraint gives from inside its handler.
///
/// A launch template version DESCRIPTION longer than the member takes is EC2's own
/// `InvalidParameterValue` with the sentence it words for that parameter
/// ([`crate::state::launch_template_version_description_too_long_message`]), whose ceiling is
/// read off the `@length` the violation reports rather than written here.
///
/// A value no BLOB can be read out of is the refusal here that is about the request's TEXT rather
/// than about a modelled rule: EC2 answers its own `InvalidParameterValue` naming the parameter a
/// caller has to fix ([`crate::state::unreadable_blob_parameter_message`], the one sentence this
/// crate words that class with — recorded for material that is all ASCII as well as for material
/// beyond it), which is the class the screen that reads a blob parameter reports
/// ([`super::blob_parameters`]).
///
/// A value outside the value set a member of one network performance DATA QUERY publishes is
/// refused by the same parameter layer the subscription surface beside it validates through, in
/// the sentence THAT READ words for it ([`crate::state::data_query_unpublished_value_message`]):
/// the two surfaces carry the same two catalogs and state a value outside them differently, so
/// the sentence is keyed on the member the walk paths rather than on the catalog alone.
///
/// A member whose refusal EC2 answers its own `InvalidParameterValue` for over AWS's OWN
/// validation clause is the one shape `crate::state` cannot word, the clause being built from the
/// violation: the boundary states the CODE and leaves the clause whole
/// ([`crate::state::catalog_refused_as_parameter_value_over_the_clause`]).
///
/// A WATERMARK name outside the rule its member publishes — its modelled `@length`, whose
/// character half the handler that attaches a watermark reads — is EC2's own `InvalidParameter`
/// with the one sentence that states that whole rule
/// ([`crate::state::invalid_watermark_name_message`]).
///
/// One ENTRY of an AMI's instance type specification, past the length an entry takes, is EC2's
/// own `InvalidParameter` with the sentence it words for that rule
/// ([`crate::state::instance_type_name_length_message`]), whose bound is read off the `@length`
/// the violation reports — the same answer the reader that takes a specification apart gives for
/// an entry outside the bound at either end. One of its two LISTS given more entries than the
/// member admits is the same code over the sentence EC2 words for THAT rule
/// ([`crate::state::instance_type_list_limit_message`]), whose limit is read off the violation
/// the same way.
///
/// One ENTRY of an `InstanceRequirements` instance-type list, past the length its member admits,
/// is EC2's own `InvalidParameterValue` over the sentence it words for that rule
/// ([`crate::state::instance_requirements_type_entry_length_message`]), which names the list a
/// caller has to fix and the maximum an entry may carry — read off the `@length` the violation
/// reports — and echoes no part of the entry.
///
/// EVERY OTHER value outside a catalog the model declares is answered for its CLASS rather than
/// for its parameter: EC2's own `InvalidParameterValue` over AWS's own validation clause for the
/// value ([`catalog_value_refused_as_a_parameter_value`], which [`ec2_refusal`] answers once no
/// parameter's own recorded sentence matched).
pub(super) fn ec2_value_refusal(violation: &aws_smithy_schema_server::Violation) -> Option<Refused> {
    use aws_smithy_schema_server::ViolationKind;

    // A value outside the catalog ONE member publishes, where EC2's own code and sentence for
    // that PARAMETER are recorded: answered from the one place both sides of dispatch read
    // them ([`crate::state::member_catalog_refusal`]), so a value the constraint walk refused
    // and one a handler resolves against the same catalog carry one code and one wording. The
    // parameter is named by the member the walk reports together with the value set it failed
    // — neither half names it alone — and a member with no recorded wording falls through to
    // the catalogs below, and from there to the framework's own clause.
    if let ViolationKind::EnumValue(allowed) = &violation.kind {
        let published: Vec<&str> = allowed.iter().map(String::as_str).collect();
        if let Some((code, message)) = crate::state::member_catalog_refusal(
            &crate::state::catalog_member_name(&violation.path),
            &published,
            violation.value.as_deref().unwrap_or_default(),
        ) {
            return Some(Refused {
                code: code.to_string(),
                message,
            });
        }
    }

    match &violation.kind {
        ViolationKind::Pattern(form) if form == crate::state::INTEGER_LITERAL_FORM => {
            // A value that is no integer at all, under a member the model declares as one: the
            // one violation this service REPORTS itself, from the screen that reads an integer
            // parameter ahead of the framework's walk
            // ([`super::integer_parameters::unreadable_integer`]). EC2 answers it under the
            // parameter-value code its clients branch on, in the sentence it words for that
            // class ([`crate::state::invalid_integer_value_message`]), which names the value
            // the request sent — bounded where that sentence is written — and neither the
            // member nor the form it expected.
            Some(Refused {
                code: crate::state::INVALID_PARAMETER_VALUE.to_string(),
                message: crate::state::invalid_integer_value_message(
                    violation.value.as_deref().unwrap_or_default(),
                ),
            })
        }
        ViolationKind::Pattern(form) if form == crate::state::BASE64_PARAMETER_FORM => {
            // A value no blob can be read out of, under a member the model declares as one: the
            // other violation this service REPORTS itself, from the screen that reads a blob
            // parameter ahead of the framework's walk
            // ([`super::blob_parameters::unreadable_blob`]). EC2 answers it under the
            // parameter-value code its clients branch on, in the one sentence this crate words
            // that class with ([`crate::state::unreadable_blob_parameter_message`], which the
            // handlers that read a NAME outside ASCII answer the valued form of), naming the
            // parameter as the API spells it and echoing no part of the value the request sent.
            Some(Refused {
                code: crate::state::INVALID_PARAMETER_VALUE.to_string(),
                message: crate::state::unreadable_blob_parameter_message(
                    &crate::state::declared_member_name(&violation.path),
                ),
            })
        }
        ViolationKind::MissingRequiredMember
            if crate::state::flex_cost_allocation_absent_document_member_message(&violation.path)
                .is_some() =>
        {
            // A member a flex cost allocation policy document REQUIRES, left out altogether.
            // Each of those members states its own absence as part of the rule the handler holds
            // the document to, so EC2 refuses it as that document rather than as a parameter of
            // its own ([`crate::state::flex_cost_allocation_absent_document_member_message`]).
            crate::state::flex_cost_allocation_absent_document_member_message(&violation.path).map(
                |message| Refused {
                    code: crate::state::INVALID_PARAMETER_VALUE.to_string(),
                    message,
                },
            )
        }
        ViolationKind::MissingRequiredMember => Some(Refused {
            code: crate::state::MISSING_PARAMETER.to_string(),
            // The sentence EC2's own validator for this operation's surface words, read off the
            // member the walk reports and the input being read
            // (`crate::state::absent_required_member_message`) — which is the sentence this
            // service's handlers answer for a member they resolve as absent themselves, so a
            // caller reads one code and one wording whichever side of dispatch found the
            // absence. Nothing of the request is echoed: an absent member carried no value.
            message: crate::state::absent_required_member_message(
                input_being_read().as_deref(),
                &violation.path,
            ),
        }),
        ViolationKind::EnumValue(allowed) if crate::state::is_caller_role_catalog(allowed) => {
            // Already elided to the framework's `MAX_ECHOED_VALUE`, so echoing it cannot
            // amplify a request into an arbitrarily long response.
            Some(Refused {
                code: crate::state::INVALID_PARAMETER_VALUE.to_string(),
                message: crate::state::caller_role_refusal_message(
                    violation.value.as_deref().unwrap_or_default(),
                ),
            })
        }
        ViolationKind::EnumValue(allowed)
            if crate::state::is_unlimited_supported_instance_family_catalog(allowed) =>
        {
            // A family outside the burstable catalog is EC2's own `InvalidInstanceFamily`
            // rather than a validation clause, in the sentence EC2 words for that parameter
            // type ([`crate::state::instance_family_refusal_message`], which the handlers
            // that resolve a family answer with too). The value it names is already elided
            // to the framework's `MAX_ECHOED_VALUE`, so echoing it cannot amplify a request
            // into an arbitrarily long response.
            Some(Refused {
                code: crate::state::INVALID_INSTANCE_FAMILY.to_string(),
                message: crate::state::instance_family_refusal_message(
                    violation.value.as_deref().unwrap_or_default(),
                ),
            })
        }
        ViolationKind::EnumValue(allowed)
            if crate::ops::create_vpc_encryption_control::vpc_encryption_controls::
                is_vpc_encryption_control_mode_catalog(allowed) =>
        {
            // A `Mode` outside the per-VPC `VpcEncryptionControlMode` catalog is EC2's own
            // `InvalidParameterValue` rather than a validation clause, in the sentence EC2
            // words for that parameter (the one `ModifyVpcEncryptionControl`'s own backstop
            // answers with, so the two cannot disagree). That sentence states the catalog and
            // echoes no part of the request at all.
            Some(Refused {
                code: crate::state::INVALID_PARAMETER_VALUE.to_string(),
                message:
                    crate::ops::create_vpc_encryption_control::vpc_encryption_controls::
                        vpc_encryption_control_mode_refusal_message(),
            })
        }
        ViolationKind::EnumValue(allowed)
            if crate::state::is_output_format_catalog(allowed) =>
        {
            // A format outside the `OutputFormat` catalog is EC2's own
            // `InvalidParameterValue` rather than a validation clause, in the sentence EC2
            // words for that parameter — it names the parameter and offers the formats it
            // accepts ([`crate::state::output_format_refusal_message`]). The value it names
            // is already elided to the framework's `MAX_ECHOED_VALUE`, so echoing it cannot
            // amplify a request into an arbitrarily long response.
            Some(Refused {
                code: crate::state::INVALID_PARAMETER_VALUE.to_string(),
                message: crate::state::output_format_refusal_message(
                    violation.value.as_deref().unwrap_or_default(),
                ),
            })
        }
        ViolationKind::EnumValue(allowed)
            if crate::state::is_capacity_reservation_instance_platform_catalog(allowed) =>
        {
            // A platform outside the `CapacityReservationInstancePlatform` catalog is EC2's
            // own `InvalidParameterValue` rather than a validation clause, in the sentence
            // EC2 words for that parameter type
            // ([`crate::state::capacity_reservation_instance_platform_refusal_message`]).
            Some(Refused {
                code: crate::state::INVALID_PARAMETER_VALUE.to_string(),
                message: crate::state::capacity_reservation_instance_platform_refusal_message(
                    violation.value.as_deref().unwrap_or_default(),
                ),
            })
        }
        ViolationKind::EnumValue(allowed)
            if crate::state::is_report_instance_reason_codes_catalog(allowed) =>
        {
            // A reason outside the `ReportInstanceReasonCodes` catalog is EC2's own
            // `InvalidParameterValue` rather than a validation clause, in the sentence EC2
            // words for that parameter type
            // ([`crate::state::report_instance_reason_code_refusal_message`]).
            Some(Refused {
                code: crate::state::INVALID_PARAMETER_VALUE.to_string(),
                message: crate::state::report_instance_reason_code_refusal_message(
                    violation.value.as_deref().unwrap_or_default(),
                ),
            })
        }
        ViolationKind::EnumValue(allowed)
            if crate::state::is_instance_type_catalog(allowed) =>
        {
            // An instance type outside the catalog the model publishes is EC2's own
            // `InvalidParameterValue` rather than a validation clause, in the sentence EC2
            // words for that parameter type ([`crate::state::instance_type_refusal_message`]).
            // Keyed on the catalog, so every member of this model that names the type an
            // instance is placed as — a launch's own, a Spot Instance request's and a Spot
            // Fleet pool's launch specification, a launch template's data — is refused in the
            // same words. The value it names is already elided to the framework's
            // `MAX_ECHOED_VALUE`, so echoing it cannot amplify a request into an arbitrarily
            // long response — and the catalog itself is NOT stated back, which is what makes
            // this sentence EC2's rather than the framework's clause.
            Some(Refused {
                code: crate::state::INVALID_PARAMETER_VALUE.to_string(),
                message: crate::state::instance_type_refusal_message(
                    violation.value.as_deref().unwrap_or_default(),
                ),
            })
        }
        ViolationKind::EnumValue(allowed)
            if crate::state::is_flow_log_parameter_catalog(allowed) =>
        {
            // A value outside one of the flow-log surface's own catalogs is refused by the
            // PARAMETER layer that surface validates its members through — the layer whose
            // clause a refused `Filter` name and a refused `FlowLogId` carry
            // ([`crate::state::parameter_format_violation_message`]) — rather than reported as
            // a model-constraint violation: EC2's `InvalidParameterValue` with that clause,
            // naming the parameter by the path the walk reports and the value the request
            // sent. The value is already elided to the framework's `MAX_ECHOED_VALUE`, so
            // echoing it cannot amplify a request into an arbitrarily long response, and the
            // catalog itself is not stated back.
            Some(Refused {
                code: crate::state::INVALID_PARAMETER_VALUE.to_string(),
                message: crate::state::parameter_format_violation_message(
                    &violation.path,
                    violation.value.as_deref().unwrap_or_default(),
                ),
            })
        }
        ViolationKind::EnumValue(allowed)
            if crate::state::is_instance_bandwidth_weighting_catalog(allowed) =>
        {
            // A weighting outside the `InstanceBandwidthWeighting` catalog is EC2's own
            // `InvalidParameterValue` rather than a validation clause, in the sentence this
            // crate words an unpublished catalog value with
            // ([`crate::state::instance_bandwidth_weighting_refusal_message`]) — which is the
            // sentence the handlers that resolve the member answer, so a caller reads one
            // wording whichever side of dispatch refused the value. Keyed on the catalog, so
            // a launch's own network performance options and the modify of one instance's are
            // refused identically. The value it names is already elided to the framework's
            // `MAX_ECHOED_VALUE`, so echoing it cannot amplify a request into an arbitrarily
            // long response.
            Some(Refused {
                code: crate::state::INVALID_PARAMETER_VALUE.to_string(),
                message: crate::state::instance_bandwidth_weighting_refusal_message(
                    violation.value.as_deref().unwrap_or_default(),
                ),
            })
        }
        ViolationKind::EnumValue(allowed)
            if crate::state::is_traffic_mirror_network_service_catalog(allowed) =>
        {
            // A network service outside the `TrafficMirrorNetworkService` catalog is EC2's own
            // `InvalidParameterValue` rather than a validation clause, in the sentence EC2
            // words for that parameter type
            // ([`crate::state::traffic_mirror_network_service_refusal_message`], which the
            // handler that resolves those members answers with too, so a caller reads one
            // wording whichever side of dispatch refused the value). The value it names is
            // already elided to the framework's `MAX_ECHOED_VALUE`, so echoing it cannot
            // amplify a request into an arbitrarily long response.
            Some(Refused {
                code: crate::state::INVALID_PARAMETER_VALUE.to_string(),
                message: crate::state::traffic_mirror_network_service_refusal_message(
                    violation.value.as_deref().unwrap_or_default(),
                ),
            })
        }
        ViolationKind::EnumValue(allowed)
            if crate::state::is_security_group_attribute_catalog(allowed) =>
        {
            // An attribute outside the `SecurityGroupAttributeName` catalog is EC2's own
            // `InvalidParameterValue` rather than a validation clause, in the per-parameter
            // sentence this crate words an attribute an action cannot act on with
            // ([`crate::state::unknown_attribute_parameter_value`], which the handler that
            // resolves the member answers with too, so a caller reads one code and one wording
            // whichever side of dispatch refused the value). The value it names is already
            // elided to the framework's `MAX_ECHOED_VALUE`, so echoing it cannot amplify a
            // request into an arbitrarily long response, and the catalog itself is not stated
            // back.
            Some(Refused {
                code: crate::state::INVALID_PARAMETER_VALUE.to_string(),
                message: crate::state::unknown_attribute_parameter_value_message(
                    violation.value.as_deref().unwrap_or_default(),
                ),
            })
        }
        ViolationKind::EnumValue(allowed)
            if crate::state::is_traffic_mirror_filter_rule_field_catalog(allowed) =>
        {
            // A property outside the `TrafficMirrorFilterRuleField` catalog is EC2's own
            // `InvalidParameterValue` rather than a validation clause, in the sentence EC2
            // words for that parameter
            // ([`crate::state::traffic_mirror_filter_rule_field_refusal_message`], which the
            // handler that resolves the member answers with too, so a caller reads one code
            // and one wording whichever side of dispatch refused the value). The value it
            // names is already elided to the framework's `MAX_ECHOED_VALUE`, so echoing it
            // cannot amplify a request into an arbitrarily long response.
            Some(Refused {
                code: crate::state::INVALID_PARAMETER_VALUE.to_string(),
                message: crate::state::traffic_mirror_filter_rule_field_refusal_message(
                    violation.value.as_deref().unwrap_or_default(),
                ),
            })
        }
        ViolationKind::EnumValue(allowed)
            if crate::state::is_traffic_mirror_session_field_catalog(allowed) =>
        {
            // A property outside the `TrafficMirrorSessionField` catalog is EC2's own
            // `InvalidParameterValue` rather than a validation clause, in the sentence EC2
            // words for that parameter
            // ([`crate::state::traffic_mirror_session_field_refusal_message`], which the handler
            // that resolves the member answers with too, so a caller reads one code and one
            // wording whichever side of dispatch refused the value). The value it names is
            // already elided to the framework's `MAX_ECHOED_VALUE`, so echoing it cannot
            // amplify a request into an arbitrarily long response.
            Some(Refused {
                code: crate::state::INVALID_PARAMETER_VALUE.to_string(),
                message: crate::state::traffic_mirror_session_field_refusal_message(
                    violation.value.as_deref().unwrap_or_default(),
                ),
            })
        }
        ViolationKind::EnumValue(allowed)
            if crate::state::is_subscription_parameter_catalog(allowed)
                && crate::state::is_network_performance_data_query_member(&violation.path) =>
        {
            // The same two catalogs, carried by a member of one DATA QUERY rather than by the
            // subscription surface beside it: the READ of network performance data words a
            // value outside a published value set in its OWN sentence
            // ([`crate::state::data_query_unpublished_value_message`]), under the same
            // parameter code, so which sentence a refusal carries is a fact of the surface the
            // member sits on. The member is named as the REQUEST spells it — the last segment
            // of the path the walk reports — and the value it names is bounded the way every
            // echoed value of this crate is.
            Some(Refused {
                code: crate::state::INVALID_PARAMETER.to_string(),
                message: crate::state::data_query_unpublished_value_message(
                    violation.path.rsplit('.').next().unwrap_or(&violation.path),
                    violation.value.as_deref().unwrap_or_default(),
                    &allowed.iter().map(String::as_str).collect::<Vec<&str>>(),
                ),
            })
        }
        ViolationKind::EnumValue(allowed)
            if crate::state::is_subscription_parameter_catalog(allowed) =>
        {
            // A value outside the catalog a network-performance metric subscription names
            // its metric or its statistic by is refused by the request-PARAMETER layer that
            // surface validates its members through — EC2's own `InvalidParameter`, the code
            // that layer answers, with the sentence it words for a value outside a published
            // value set ([`crate::state::unpublished_enum_value_message`], which the handlers
            // that resolve those members answer with too, so a caller reads one code and one
            // wording whichever side of dispatch refused the value). The value it names is
            // bounded the way every echoed value of this crate is, and the member is named as
            // the API spells it, read off the path the walk reports.
            Some(Refused {
                code: crate::state::INVALID_PARAMETER.to_string(),
                message: crate::state::unpublished_enum_value_message(
                    &crate::state::parameter_member_name(&violation.path),
                    violation.value.as_deref().unwrap_or_default(),
                    &allowed.iter().map(String::as_str).collect::<Vec<&str>>(),
                ),
            })
        }
        ViolationKind::EnumValue(allowed)
            if crate::state::is_payer_responsibility_type_catalog(allowed) =>
        {
            // An account outside the `PayerResponsibilityType` catalog is EC2's own
            // `InvalidParameter` — the code an EC2 client branches on for a parameter error —
            // rather than the framework's model-constraint code, in the sentence EC2 words for
            // that parameter type
            // ([`crate::state::invalid_payer_responsibility_message`], which the handler that
            // resolves the member answers with too, so a caller reads one code and one wording
            // whichever side of dispatch refused the value). That sentence states the accounts
            // AWS names and echoes no part of the request at all.
            Some(Refused {
                code: crate::state::INVALID_PARAMETER.to_string(),
                message: crate::state::invalid_payer_responsibility_message(),
            })
        }
        ViolationKind::EnumValue(allowed)
            if crate::state::is_ipam_policy_resource_type_catalog(allowed) =>
        {
            // A resource type outside the `IpamPolicyResourceType` catalog is EC2's own
            // `InvalidParameterValue` rather than a validation clause, in the sentence EC2
            // words for that parameter type
            // ([`crate::state::ipam_policy_resource_type_refusal_message`], which the handlers
            // that resolve those members answer with too, so a caller reads one code and one
            // wording whichever side of dispatch refused the value). The value it names is
            // already elided to the framework's `MAX_ECHOED_VALUE`, so echoing it cannot
            // amplify a request into an arbitrarily long response, and the catalog itself is
            // not stated back.
            Some(Refused {
                code: crate::state::INVALID_PARAMETER_VALUE.to_string(),
                message: crate::state::ipam_policy_resource_type_refusal_message(
                    violation.value.as_deref().unwrap_or_default(),
                ),
            })
        }
        ViolationKind::EnumValue(allowed)
            if crate::state::is_location_type_catalog(allowed) =>
        {
            // A location type outside the `LocationType` catalog is EC2's own
            // `InvalidParameterValue` rather than a validation clause, in the sentence EC2
            // words for that parameter type ([`crate::state::location_type_refusal_message`],
            // which the handler that resolves the member answers with too, so a caller reads
            // one code and one wording whichever side of dispatch refused the value). That
            // sentence states the location types a caller may choose from — the catalog the
            // model publishes, in the order AWS offers them — and the value it names is
            // already elided to the framework's `MAX_ECHOED_VALUE`, so echoing it cannot
            // amplify a request into an arbitrarily long response.
            Some(Refused {
                code: crate::state::INVALID_PARAMETER_VALUE.to_string(),
                message: crate::state::location_type_refusal_message(
                    violation.value.as_deref().unwrap_or_default(),
                ),
            })
        }
        ViolationKind::EnumValue(allowed)
            if crate::state::is_vpc_endpoint_type_catalog(allowed) =>
        {
            // An endpoint type outside the `VpcEndpointType` catalog is the one refusal of
            // this class EC2 answers a code of its OWN for
            // ([`crate::state::INVALID_VPC_ENDPOINT_TYPE`]) rather than a parameter code,
            // over the sentence it words for that parameter type
            // ([`crate::state::unrecognized_vpc_endpoint_type_message`]) — which names the
            // value it could not read and the types it accepts, rather than the whole
            // modelled catalog. The value is already elided to the framework's
            // `MAX_ECHOED_VALUE`, so echoing it cannot amplify a request into an arbitrarily
            // long response.
            Some(Refused {
                code: crate::state::INVALID_VPC_ENDPOINT_TYPE.to_string(),
                message: crate::state::unrecognized_vpc_endpoint_type_message(
                    violation.value.as_deref().unwrap_or_default(),
                ),
            })
        }
        ViolationKind::EnumValue(allowed) if crate::state::is_resource_type_catalog(allowed) => {
            // A tag specification naming a resource type EC2 cannot read as one at all is
            // refused by the request-PARAMETER layer that reads it: EC2's own
            // `InvalidParameter`, the code that layer answers, with the sentence it words
            // about the OPERATION the request named rather than about a value set
            // ([`crate::state::untaggable_resource_type_message`]) — which resource types a
            // call may tag being a fact of that call. The value is already elided to the
            // framework's `MAX_ECHOED_VALUE`, so echoing it cannot amplify a request into an
            // arbitrarily long response, and the catalog itself is not stated back.
            Some(Refused {
                code: crate::state::INVALID_PARAMETER.to_string(),
                message: crate::state::untaggable_resource_type_message(
                    violation.value.as_deref().unwrap_or_default(),
                ),
            })
        }
        ViolationKind::EnumValue(allowed)
            if crate::state::is_key_pair_parameter_catalog(allowed) =>
        {
            // A value outside one of the catalogs that name the TYPE or the FORMAT a key pair
            // is minted in is refused under EC2's parameter-value code over AWS's OWN
            // validation clause for the value — the sentence the framework builds from the
            // violation, which names the member, the value the request sent and the value set
            // it failed. RECORDED: that clause IS what AWS answers for these two members, so
            // only the CODE is this service's and nothing of one run's request is written
            // here. The clause is built from this violation alone, because EC2 reports one
            // parameter at a time.
            Some(Refused {
                code: crate::state::INVALID_PARAMETER_VALUE.to_string(),
                message: aws_smithy_schema_server::envelope(::std::slice::from_ref(violation))
                    .unwrap_or_default(),
            })
        }
        ViolationKind::EnumValue(allowed)
            if crate::state::catalog_refused_as_parameter_value_over_the_clause(
                &crate::state::parameter_member_name(&violation.path),
                allowed,
            ) =>
        {
            // A member whose refusal EC2 answers its own `InvalidParameterValue` for over AWS's
            // OWN validation clause for the value — the sentence the framework builds from the
            // violation, naming the member, the value the request sent and the value set it
            // failed. RECORDED: that clause IS what AWS answers for this parameter, so only the
            // CODE is this service's and nothing of one run's request is written here. Keyed on
            // the member together with its value set, because the two words that catalog
            // publishes are published by many other members of this model
            // ([`crate::state::catalog_refused_as_parameter_value_over_the_clause`]). The clause
            // is built from this violation alone, because EC2 reports one parameter at a time.
            Some(Refused {
                code: crate::state::INVALID_PARAMETER_VALUE.to_string(),
                message: aws_smithy_schema_server::envelope(::std::slice::from_ref(violation))
                    .unwrap_or_default(),
            })
        }
        ViolationKind::MinLength(_) | ViolationKind::MaxLength(_)
            if crate::state::is_image_watermark_name_member(&violation.path) =>
        {
            // The LENGTH half of the WATERMARK-name rule. "Constraints: 3-128 alphanumeric
            // characters, parentheses (()), square brackets ([]), spaces ( ), periods (.),
            // slashes (/), dashes (-), single quotes ('), at-signs (@), or underscores(_)"
            // (`AttachImageWatermarkRequest$WatermarkName`) is ONE rule, whose character half
            // this service reads inside the handler that attaches a watermark: EC2 answers its
            // own `InvalidParameter` and the one sentence that states the whole rule for either
            // half ([`crate::state::invalid_watermark_name_message`]), so a caller reads one
            // code and one wording whichever side of dispatch refused the name. Nothing of the
            // request is echoed: the sentence states the rule.
            Some(Refused {
                code: crate::state::INVALID_PARAMETER.to_string(),
                message: crate::state::invalid_watermark_name_message(),
            })
        }
        ViolationKind::MaxLength(maximum)
            if crate::state::names_one_instance_requirements_type_entry(&violation.path)
                && crate::state::instance_requirements_type_list_member(&violation.path)
                    .is_some() =>
        {
            // One ENTRY of an `InstanceRequirements` instance-type list, past the length the
            // member admits: `AllowedInstanceTypeSet`'s and `ExcludedInstanceTypeSet`'s members
            // each publish a `@length` of 1..30. EC2 answers its own `InvalidParameterValue` —
            // the code its clients branch on for a parameter whose value it cannot use — over
            // the sentence it words for THAT rule
            // ([`crate::state::instance_requirements_type_entry_length_message`]), which names
            // the LIST a caller has to fix and the maximum an entry may carry, read off the
            // `@length` this violation reports rather than written here. Nothing of the request
            // is echoed: the sentence states the rule, not the entry that broke it. Keyed on the
            // member the walk reports, so every operation that takes a requirement set — the
            // instance-type preview, a fleet's launch template overrides — answers it
            // identically.
            crate::state::instance_requirements_type_list_member(&violation.path).map(|member| {
                Refused {
                    code: crate::state::INVALID_PARAMETER_VALUE.to_string(),
                    message: crate::state::instance_requirements_type_entry_length_message(
                        member,
                        usize::try_from(*maximum).unwrap_or_default(),
                    ),
                }
            })
        }
        ViolationKind::MaxLength(maximum)
            if crate::state::is_image_instance_type_list(&violation.path) =>
        {
            // One LIST of an AMI's instance type specification, given more entries than it
            // admits: "maximum 100 entries"
            // (`InstanceTypeSpecificationRequest$SupportedInstanceTypes`). EC2 answers its own
            // `InvalidParameter` over the sentence it words for that rule
            // ([`crate::state::instance_type_list_limit_message`], which the reader that takes a
            // specification apart answers too), whose limit is read off the `@length` this
            // violation reports rather than written here. Nothing of the request is echoed: the
            // sentence states the limit, not the count that was sent.
            Some(Refused {
                code: crate::state::INVALID_PARAMETER.to_string(),
                message: crate::state::instance_type_list_limit_message(
                    usize::try_from(*maximum).unwrap_or(crate::state::MAX_INSTANCE_TYPE_ENTRIES),
                ),
            })
        }
        ViolationKind::MaxLength(maximum)
            if crate::state::is_image_instance_type_entry(&violation.path) =>
        {
            // One ENTRY of an AMI's instance type specification, past the length an entry
            // takes: "each entry must be 1-24 characters"
            // (`InstanceTypeSpecificationRequest$SupportedInstanceTypes`). EC2 answers its own
            // `InvalidParameter` over the sentence it words for that rule
            // ([`crate::state::instance_type_name_length_message`], which the reader that takes
            // a specification apart answers too), whose upper bound is read off the `@length`
            // this violation reports rather than written here. Nothing of the request is echoed:
            // the sentence states the rule.
            Some(Refused {
                code: crate::state::INVALID_PARAMETER.to_string(),
                message: crate::state::instance_type_name_length_message(
                    usize::try_from(*maximum)
                        .unwrap_or(crate::state::MAX_INSTANCE_TYPE_ENTRY_CHARS),
                ),
            })
        }
        ViolationKind::MinValue(minimum)
            if violation.path == crate::state::MAX_RESULTS_MEMBER_PATH =>
        {
            let value = violation.value.as_deref().unwrap_or_default();
            // Which code and which sentence depend on what the value IS — a page size the
            // operation will not page with, or no page size at all
            // ([`crate::state::max_results_refusal`], which answers both so they cannot
            // disagree). Only the two words EC2 was recorded varying per operation come from
            // the input shape this walk is reading.
            let (code, message) = crate::state::max_results_refusal(
                input_being_read().as_deref(),
                &violation.path,
                value,
                minimum,
            );
            Some(Refused {
                code: code.to_string(),
                message,
            })
        }
        ViolationKind::MaxValue(maximum)
            if violation.path == crate::state::MAX_RESULTS_MEMBER_PATH =>
        {
            // A page size the operation will not page with because it is too LARGE: EC2's own
            // code for a page size it cannot use, naming the value, the parameter and the
            // bound the member's own `@range` publishes — so an operation with another
            // ceiling is refused with its own. Which code, and the two words EC2 varies in
            // that sentence, come from the input shape this walk is reading
            // ([`crate::state::recorded_page_size_code`],
            // [`crate::state::page_size_outside_range_message`]).
            let input_shape = input_being_read();
            let code = crate::state::recorded_page_size_code(
                input_shape.as_deref(),
                crate::state::PageSizeBound::Largest,
            )
            .unwrap_or(crate::state::INVALID_MAX_RESULTS);
            Some(Refused {
                code: code.to_string(),
                message: crate::state::page_size_outside_range_message(
                    input_shape.as_deref(),
                    violation.value.as_deref().unwrap_or_default(),
                    maximum,
                    crate::state::PageSizeBound::Largest,
                ),
            })
        }
        ViolationKind::EnumValue(allowed)
            if crate::state::is_fleet_instance_match_criteria_catalog(allowed) =>
        {
            // "Currently, Capacity Reservation Fleets support `open` instance matching
            // criteria only" (`CreateCapacityReservationFleetRequest$InstanceMatchCriteria`):
            // a Fleet asked for any other criteria is a parameter carrying a value the service
            // cannot use, which EC2 answers its own `InvalidParameterValue` for rather than as
            // a validation clause, in the sentence it words for THAT member
            // ([`crate::state::fleet_instance_match_criteria_refusal_message`]) — which is what
            // the handler that resolves this member answers too, so a caller reads one wording
            // whichever side of dispatch refused the value. The value it names is already
            // elided to the framework's `MAX_ECHOED_VALUE`, so echoing it cannot amplify a
            // request into an arbitrarily long response.
            Some(Refused {
                code: crate::state::INVALID_PARAMETER_VALUE.to_string(),
                message: crate::state::fleet_instance_match_criteria_refusal_message(
                    violation.value.as_deref().unwrap_or_default(),
                ),
            })
        }
        ViolationKind::EnumValue(allowed) if crate::state::is_ek_pub_key_catalog(allowed) => {
            // A value outside the catalog the FORM or the TYPE of a NitroTPM endorsement key
            // is named by ("the required public endorsement key format" / "… key type",
            // `GetInstanceTpmEkPubRequest$KeyFormat` / `$KeyType`) is a parameter carrying a
            // value the service cannot use, which EC2 answers its own `InvalidParameterValue`
            // for rather than as a validation clause — in the one sentence it words for this
            // error class ([`crate::state::EK_PUB_KEY_REFUSAL_MESSAGE`]), which is fixed text,
            // so nothing of the request is echoed into it.
            Some(Refused {
                code: crate::state::INVALID_PARAMETER_VALUE.to_string(),
                message: crate::state::EK_PUB_KEY_REFUSAL_MESSAGE.to_string(),
            })
        }
        ViolationKind::MinLength(_) | ViolationKind::MaxLength(_)
            if crate::state::is_image_name_member(
                input_being_read().as_deref(),
                &violation.path,
            ) =>
        {
            // The LENGTH half of the AMI-name constraint. "Constraints: 3-128 alphanumeric
            // characters, parentheses (()), square brackets ([]), spaces ( ), periods (.),
            // slashes (/), dashes (-), single quotes ('), at-signs (@), or underscores(_)"
            // (`RegisterImageRequest$Name`) is ONE rule, whose character half this service
            // reads inside the handlers that store an AMI: EC2 answers its own
            // `InvalidAMIName.Malformed` and the one sentence that states the whole rule for
            // either half ([`crate::state::INVALID_AMI_NAME_MALFORMED_MESSAGE`]), so a caller
            // reads one code and one wording whichever side of dispatch refused the name.
            // Nothing of the request is echoed: the sentence states the rule.
            Some(Refused {
                code: crate::state::INVALID_AMI_NAME_MALFORMED.to_string(),
                message: crate::state::INVALID_AMI_NAME_MALFORMED_MESSAGE.to_string(),
            })
        }
        ViolationKind::MinLength(_) | ViolationKind::MaxLength(_) | ViolationKind::Pattern(_)
            if crate::state::is_launch_template_name_member(&violation.path) =>
        {
            // BOTH halves of the launch-template NAME rule. The modelled `LaunchTemplateName`
            // publishes an `@length` of 3..128 and a `@pattern` of
            // `^[a-zA-Z0-9\(\)\.\-/_]+$`, which EC2 states to a caller as ONE rule: a value
            // outside either half is no launch template name at all, answered with EC2's own
            // `InvalidLaunchTemplateName.MalformedException` and the one sentence that states
            // the whole rule ([`crate::state::INVALID_LAUNCH_TEMPLATE_NAME_MALFORMED_MESSAGE`])
            // — the same answer the create whose name member carries no modelled constraint
            // gives from inside the handler, so a caller reads one code and one wording
            // whichever side of dispatch refused the name. Keyed on the MEMBER the walk reports
            // ([`crate::state::is_launch_template_name_member`]), so every operation that names
            // a template by name — one name or an element of a list of them — is refused
            // identically. Nothing of the request is echoed: the sentence states the rule.
            Some(Refused {
                code: crate::state::INVALID_LAUNCH_TEMPLATE_NAME_MALFORMED.to_string(),
                message: crate::state::INVALID_LAUNCH_TEMPLATE_NAME_MALFORMED_MESSAGE.to_string(),
            })
        }
        ViolationKind::MaxLength(maximum)
            if crate::state::is_launch_template_version_description_member(
                input_being_read().as_deref(),
                &violation.path,
            ) =>
        {
            // A launch template version described with more text than the member takes: EC2
            // answers its own `InvalidParameterValue` over the sentence it words for that
            // parameter
            // ([`crate::state::launch_template_version_description_too_long_message`]), which
            // states the first length it refuses — one past the `@length` maximum this
            // violation reports, so the ceiling comes from the model rather than from a number
            // written here — and echoes no part of the description the request sent.
            Some(Refused {
                code: crate::state::INVALID_PARAMETER_VALUE.to_string(),
                message: crate::state::launch_template_version_description_too_long_message(
                    *maximum,
                ),
            })
        }
        ViolationKind::Pattern(_) | ViolationKind::MinLength(_) | ViolationKind::MaxLength(_)
            if crate::state::is_network_insights_address_member(
                input_being_read().as_deref(),
                &violation.path,
            ) && super::network_insights_path_requests::names_no_destination() =>
        {
            // A create of a path that names NO DESTINATION, which EC2 answers for the
            // destination it is missing rather than for the form of an address it did state. A
            // path is analyzed BETWEEN two ends, and its destination end is named either by the
            // resource there (`CreateNetworkInsightsPathRequest$Destination`) or by the address
            // the source reaches it at (`FilterAtSource.DestinationAddress`), so a request
            // carrying neither has not said what to analyze toward at all — a requirement over
            // the request as a whole, which the model cannot declare on either member and which
            // EC2 therefore answers with its own `MissingParameter` naming both parameters
            // ([`crate::state::NETWORK_INSIGHTS_PATH_DESTINATION_REQUIRED_MESSAGE`]). It stands
            // in front of the ADDRESS rules the model declares, so a caller is told what the
            // request is missing rather than sent to correct an address that was never the
            // problem. The same requirement is answered from inside the handler for a request
            // whose addresses the model admits, so the two cannot drift apart.
            Some(Refused {
                code: crate::state::MISSING_PARAMETER.to_string(),
                message: crate::state::NETWORK_INSIGHTS_PATH_DESTINATION_REQUIRED_MESSAGE
                    .to_string(),
            })
        }
        ViolationKind::MinLength(_) | ViolationKind::MaxLength(_) | ViolationKind::Pattern(_)
            if crate::state::is_network_insights_address_member(
                input_being_read().as_deref(),
                &violation.path,
            ) =>
        {
            // BOTH halves of the rule an ADDRESS member of a Reachability Analyzer path is held
            // to. The modelled `IpAddress` publishes a `@length` and a `@pattern`, which are two
            // readings of one rule — the value is an address — so a value outside either is
            // refused exactly as the handler refuses a value that is shaped like an address but
            // is none (`crate::state::require_network_insights_address`): EC2's own
            // `InvalidParameterValue` over the sentence this surface states a member's value
            // being wrong in, naming the member as the API spells it and the value the request
            // sent. One code and one wording whichever side of dispatch found it.
            Some(Refused {
                code: crate::state::INVALID_PARAMETER_VALUE.to_string(),
                message: crate::state::network_insights_invalid_member_message(
                    &crate::state::declared_member_name(&violation.path),
                    violation.value.as_deref().unwrap_or_default(),
                ),
            })
        }
        ViolationKind::MinValue(_) | ViolationKind::MaxValue(_)
            if crate::state::is_network_insights_port_member(
                input_being_read().as_deref(),
                &violation.path,
            ) =>
        {
            // A PORT member of that same path, outside the `@range` the modelled `Port`
            // publishes: the surface states every member whose value it cannot use in ONE
            // sentence ([`crate::state::network_insights_invalid_member_message`]), so a port
            // outside its range is refused in the same words as an address that is no address —
            // naming the member whose VALUE the service could not use, which for an endpoint of
            // a filter's port range is the range itself ([`network_insights_port_message`]).
            Some(Refused {
                code: crate::state::INVALID_PARAMETER_VALUE.to_string(),
                message: network_insights_port_message(violation),
            })
        }
        ViolationKind::MinLength(_) | ViolationKind::MaxLength(_) | ViolationKind::Pattern(_)
            if crate::state::is_flex_cost_allocation_policy_id_member(&violation.path) =>
        {
            // BOTH halves of the rule a flex cost allocation POLICY ID is held to. The modelled
            // `FlexCostAllocationPolicyId` publishes an `@length` of 22..22 and a `@pattern`,
            // which are two readings of one rule — the value is an id EC2 could have issued — so
            // a value outside either is refused exactly as the handler refuses one it could never
            // have issued ([`crate::state::invalid_flex_cost_allocation_policy_id`]): EC2's own
            // id-malformed code for this resource over the sentence AWS words for it, which is
            // what lets a caller tell "not a policy id" from "no such policy". Keyed on the
            // MEMBER the walk paths, so the single id and an element of a list of them are
            // refused identically.
            Some(Refused {
                code: crate::state::INVALID_FLEX_COST_ALLOCATION_POLICY_ID_MALFORMED.to_string(),
                message: crate::state::flex_cost_allocation_policy_id_malformed_message(
                    violation.value.as_deref().unwrap_or_default(),
                ),
            })
        }
        ViolationKind::MinLength(_)
        | ViolationKind::MaxLength(_)
        | ViolationKind::Pattern(_)
            if crate::state::is_flex_cost_allocation_policy_association_id_member(
                &violation.path,
            ) =>
        {
            // BOTH halves of the rule a flex cost allocation policy ASSOCIATION ID is held to,
            // on the terms of the policy id above: the modelled
            // `FlexCostAllocationPolicyAssociationId` publishes an `@length` of 27..27 and a
            // `@pattern`, which are two readings of one rule — the value is an id EC2 could have
            // issued — so a value outside either is refused with this resource's own
            // id-malformed code over the sentence AWS words for it
            // ([`crate::state::flex_cost_allocation_policy_association_id_malformed_message`]),
            // which is what lets a caller tell "not an association id" from "no such
            // association" and is the code its clients key retry and skip logic on. Keyed on the
            // MEMBER the walk paths, so the single id and an element of a list of them are
            // refused identically whichever operation named it.
            Some(Refused {
                code: crate::state::INVALID_FLEX_COST_ALLOCATION_POLICY_ASSOCIATION_ID_MALFORMED
                    .to_string(),
                message: crate::state::flex_cost_allocation_policy_association_id_malformed_message(
                    violation.value.as_deref().unwrap_or_default(),
                ),
            })
        }
        ViolationKind::MinLength(_)
        | ViolationKind::MaxLength(_)
        | ViolationKind::Pattern(_)
        | ViolationKind::EnumValue(_)
            if crate::state::flex_cost_allocation_document_rule_message(
                &violation.path,
                violation.value.as_deref().unwrap_or_default(),
            )
            .is_some() =>
        {
            // A member INSIDE a flex cost allocation policy document whose own modelled rule the
            // request broke. EC2 refuses such a document as a WHOLE — naming the request member
            // it arrived under and the rule one of its members broke — which is how the handler
            // that reads a document refuses every other rule it holds one to
            // ([`crate::state::flex_cost_allocation_document_rule_message`], which answers the
            // handler's own reason for each member), so a caller reads one wording whichever side
            // of dispatch found the fault. The value a reason names is already elided to the
            // framework's `MAX_ECHOED_VALUE` and is bounded again where the reason is built.
            crate::state::flex_cost_allocation_document_rule_message(
                &violation.path,
                violation.value.as_deref().unwrap_or_default(),
            )
            .map(|message| Refused {
                code: crate::state::INVALID_PARAMETER_VALUE.to_string(),
                message,
            })
        }
        ViolationKind::MinValue(_) | ViolationKind::MaxValue(_)
            if crate::state::is_completion_duration_member(&violation.path) =>
        {
            // The completion duration a time-based snapshot copy is asked for, outside the
            // `@range` its member publishes. EC2 states that range and the INCREMENT the
            // duration has to be a whole number of as ONE rule, in its own sentence for the
            // parameter ([`crate::state::completion_duration_refusal_message`]) under the
            // parameter-value code its clients branch on — which is the same answer the handler
            // that reads the increment gives, so the two cannot disagree. The value it names is
            // already elided to the framework's `MAX_ECHOED_VALUE`, so echoing it cannot amplify
            // a request into an arbitrarily long response.
            Some(Refused {
                code: crate::state::INVALID_PARAMETER_VALUE.to_string(),
                message: crate::state::completion_duration_refusal_message(
                    violation.value.as_deref().unwrap_or_default(),
                ),
            })
        }
        ViolationKind::MinValue(_) | ViolationKind::MaxValue(_)
            if crate::state::range_refused_as_invalid_request(input_being_read().as_deref()) =>
        {
            // The surfaces recorded answering EC2's own `InvalidRequest` for a value outside a
            // member's published `@range`
            // ([`crate::state::RANGE_REFUSED_AS_INVALID_REQUEST_INPUT_SHAPES`]) answer that
            // code over AWS's OWN validation clause for the value — the sentence the framework
            // builds from the violation (`aws_smithy_schema_server::envelope`), which names the
            // member, the value the request sent and the bound the member's `@range`
            // publishes. Only the CODE is this service's, so an operation with another bound is
            // refused with its own and nothing of one run's request is written here. The clause
            // is built from this violation alone, because EC2 reports one parameter at a time.
            Some(Refused {
                code: crate::state::INVALID_REQUEST.to_string(),
                message: aws_smithy_schema_server::envelope(::std::slice::from_ref(violation))
                    .unwrap_or_default(),
            })
        }
        ViolationKind::MaxLength(maximum)
            if crate::state::list_count_refused_as_limit_exceeded(
                input_being_read().as_deref(),
                &violation.path,
            ) =>
        {
            // A LIST given more entries than its own `@length` admits. The entries are not a
            // value EC2 quotes back: it answers its own `InvalidParameterValue` over the sentence
            // that states the LIMIT and the parameter
            // ([`crate::state::list_exceeds_limit_message`]), with the limit read off this
            // violation — so the bound comes from the model rather than from a number written
            // here — and the member named as the model declares it. Keyed on the member whose
            // wording is recorded, because the surfaces of one feature were recorded stating this
            // class differently from each other.
            Some(Refused {
                code: crate::state::INVALID_PARAMETER_VALUE.to_string(),
                message: crate::state::list_count_refusal_message(
                    input_being_read().as_deref(),
                    &violation.path,
                    *maximum,
                    violation.value.as_deref(),
                ),
            })
        }
        _ => None,
    }
}

/// The sentence this service words a PORT of a Reachability Analyzer path outside the published
/// `Port` range with.
///
/// Which MEMBER's value EC2 reports is the member the request carried that value as part of: a
/// port range a filter scopes an end by is a structure of two ends
/// (`PathRequestFilter$SourcePortRange` targets `RequestFilterPortRange`), so a port of one is an
/// ENDPOINT rather than a parameter of its own, and the refusal names the range and renders the
/// whole of it as the request stated it
/// ([`crate::state::network_insights_filter_port_range_message`]) — including the end that is
/// inside the bound, which the walk reports no violation for and which is read off the request
/// itself ([`super::network_insights_path_requests`]). The path's own destination port is a port
/// of the REQUEST and is named as the member it is, in this surface's one sentence for a member's
/// value being wrong.
fn network_insights_port_message(violation: &aws_smithy_schema_server::Violation) -> String {
    let named_member = |path: &str| {
        crate::state::network_insights_invalid_member_message(
            &crate::state::declared_member_name(path),
            violation.value.as_deref().unwrap_or_default(),
        )
    };
    // A port that is an endpoint of a range, for a call whose request this front door read: the
    // range, stated whole. A call it holds nothing for — one answered without the request having
    // been read at all — keeps the member the violation itself names.
    let Some(range) = crate::state::network_insights_filter_port_range(
        input_being_read().as_deref(),
        &violation.path,
    ) else {
        return named_member(&violation.path);
    };
    let Some((from_port, to_port)) = super::network_insights_path_requests::stated_port_range(range)
    else {
        return named_member(&violation.path);
    };
    crate::state::network_insights_filter_port_range_message(
        &crate::state::declared_member_name(range),
        from_port.as_deref(),
        to_port.as_deref(),
    )
}
