Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: b0f96acd1a31d1c31c5460ded05f771d5adc136e

# State the uncoded ValidationException once: five handler sites open-code the shape `uncoded_validation_refusal` says it is the one place for

_Filed: 2026-12-22T03:58:51Z_
_Operation: TagResource | Class: maintainability_

> _Note: this issue was identified against the code base at commit `b0f96acd1a31d1c31c5460ded05f771d5adc136e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::uncoded_validation_refusal` exists precisely to be the ONE place this service composes the service-common `ValidationException` that carries NO `ErrorCode` member, and its own doc says so. But it is declared private to `state.rs` and only two conditions reach it (the unissued pagination token and the store ceiling). The other three conditions this service answers with that same uncoded shape — the prose-only AWS tag-pair rules on a request's `Tags`, the same rules on the AWS half of a property mapping, and the per-resource tag ceiling — each compose the identical four-field struct literal inline in a handler, five sites in all (`TagResource` writes it twice in one `handle`). So the helper's doc claims a completeness the code under it does not have, and the shape, the deliberate absence of the `ErrorCode` member, and the status are decided in six places instead of one: a later change to how this service renders an uncoded refusal has to be made six times, and a site that misses it drifts from the rest. The fix is to make the existing helper reachable from `crate::ops` and call it from the five sites, passing each operation's own `ValidationException` variant exactly as `BoundedStore::admits_another` and `resume_page_after` already do — every response byte and status is unchanged, because the helper builds the same `ValidationException { error_code: None, message: Some(message) }` in the same `Scaffolded::Modeled` channel.

## Evidence

The helper and its completeness claim — services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/state.rs:3981-3999:

    /// The service-common `ValidationException` with NO `ErrorCode` member, carrying
    /// `message`, in the error channel of whichever operation refused the request.
    ///
    /// The shape half of every refusal this service states no code for — a `NextToken` no
    /// listing of this service issued
    /// ([`...::resume_page_after`]) and a
    /// store that already holds every record it keeps ([`BoundedStore::admits_another`]) — so
    /// the shape, the ABSENCE of the member and the status the shape's own `@httpError`
    /// declares are decided in one place and each condition states only its own sentence.
    ...
    fn uncoded_validation_refusal<E>(
        message: String,
        into_modeled: impl FnOnce(ValidationException) -> E,
    ) -> crate::scaffolded::Scaffolded<E> {
        crate::scaffolded::Scaffolded::Modeled(into_modeled(ValidationException {
            error_code: None,
            message: Some(message),
        }))
    }

(note `fn`, not `pub fn`: no handler can reach it.)

The five sites that compose the same thing themselves:

1. src/ops/tag_resource.rs:178-183 —
        crate::state::validate_tags(&input.tags).map_err(|message| {
            TagResourceErrorModeled::ValidationException(ValidationException {
                error_code: None,
                message: Some(message),
            })
        })?;

2. src/ops/tag_resource.rs:234-239 (the per-resource tag ceiling, the SAME composition a second time in one handler) —
        let resource_arn = merged.map_err(|message| {
            TagResourceErrorModeled::ValidationException(ValidationException {
                error_code: None,
                message: Some(message),
            })
        })?;

3. src/ops/create_gateway.rs:187-194 —
        let tags = crate::state::tag_map(input.tags.as_deref().unwrap_or(&[])).map_err(
            |message| {
                CreateGatewayErrorModeled::ValidationException(ValidationException {
                    error_code: None,
                    message: Some(message),
                })
            },
        )?;

4. src/ops/import_hypervisor_configuration.rs:188-197 —
        let tags = crate::state::tag_map(input.tags.as_deref().unwrap_or(&[])).map_err(
            |message| {
                ImportHypervisorConfigurationErrorModeled::ValidationException(
                    ValidationException {
                        error_code: None,
                        message: Some(message),
                    },
                )
            },
        )?;

5. src/ops/put_hypervisor_property_mappings.rs:242-251 —
        crate::state::validate_tag_mappings(&input.vmware_to_aws_tag_mappings).map_err(
            |message| {
                PutHypervisorPropertyMappingsErrorModeled::ValidationException(
                    ValidationException {
                        error_code: None,
                        message: Some(message),
                    },
                )
            },
        )?;

That these three conditions really are uncoded refusals of this service — i.e. that the helper's enumeration of "every refusal this service states no code for" is short by three — is stated by the crate's own census test, tests/all/validation_census_names_every_cause.rs:20-29:

    //! The table spans the class the rule generalises over: every condition this service answers
    //! the shape with ... the prose-only AWS tag-pair rules on a request's `Tags` and on
    //! the AWS half of a property mapping, the per-resource tag ceiling a merge is judged
    //! against, an activation key naming no activation, a pagination token no listing issued ...

The crate has already hoisted the sibling case: src/state.rs:4012-4016 records that "The two operations that grow a store answered that condition with the same four parts written out twice ... so the parts are decided here instead ([`Self::admits_another`])", and `admits_another` (src/state.rs:4124-4127) reaches the refusal through `uncoded_validation_refusal`. The five sites above are the same duplication, un-hoisted.

Test coverage that must stay green and unchanged: tests/all/validation_census_names_every_cause.rs (drives each of these conditions over the wire and asserts the answer carries no `ErrorCode`), tests/all/aws_tag_rules_span_every_tag_pair.rs, tests/all/tag_rules_precede_the_resource_lookup.rs, tests/all/put_hypervisor_property_mappings.rs and tests/all/store_ceiling_refusal_has_one_constructor.rs. The replacement emits byte-identical bodies and the same 400, so none of them changes.

## Steps to Reproduce

1. Open services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/state.rs and read the doc of `uncoded_validation_refusal` at lines 3981-3992: it states it is "The shape half of every refusal this service states no code for" and names exactly two conditions.
2. Note at line 3996 that the function is declared `fn`, not `pub fn`, so no module under `crate::ops` can call it.
3. Grep the crate for the same composition: `rg -n 'error_code: None' services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops` — it returns the five handler sites listed in the evidence (tag_resource.rs twice, create_gateway.rs, import_hypervisor_configuration.rs, put_hypervisor_property_mappings.rs), each building `ValidationException { error_code: None, message: Some(message) }` by hand.
4. Read tests/all/validation_census_names_every_cause.rs:20-29, which states that the AWS tag-pair rules, the property-mapping tag rules and the per-resource tag ceiling are among the conditions this service answers that shape with — i.e. three conditions the helper's doc omits.
5. Compare with the already-hoisted sibling at src/state.rs:4012-4016 and 4124-4127, where the store-ceiling refusal was moved behind `uncoded_validation_refusal` for exactly this reason.
