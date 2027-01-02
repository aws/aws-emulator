// SPDX-License-Identifier: CC0-1.0

//! How each ECHO MODE a caller of this module asks for is APPLIED to the violations of one
//! built input: the one place every mode's own reading lives.
//!
//! Split out of the module root because that root is one file of this shared crate and has a
//! length budget of its own; nothing else moved with it, and every name it reads is the root's
//! (`use super::*`).

use super::*;

/// Every violation of ONE built input, with `echoes` deciding which value echo each clause
/// carries — the walk every caller of this module reaches, over the input as
/// `constraints::validate` and the echo walks read one.
///
/// `input` is the built input and `schema` its operation's input schema, read through
/// `SerializableStruct` rather than as the operation's own type: nothing here is about which
/// type carried the request, so one body serves every operation of every service.
pub(super) fn refusing_of_built_input(
    input: &dyn SerializableStruct,
    schema: &Schema,
    echoes: Echoes,
) -> Refusing {
    let violations = constraints::validate(input, schema);
    match echoes {
                Echoes::Submitted => Refusing {
                    violations: with_submitted_values(violations, input, schema),
                    lists: HashMap::new(),
                    echoes: Vec::new(),
                },
                Echoes::SubmittedUpTo(max_echo) => Refusing {
                    violations: with_submitted_values_up_to(
                        violations,
                        input,
                        schema,
                        max_echo,
                    ),
                    lists: HashMap::new(),
                    echoes: Vec::new(),
                },
                Echoes::SubmittedWithholdingSensitive => Refusing {
                    violations: submitted_values_up_to(
                        violations,
                        input,
                        schema,
                        MAX_RESTORED_ECHO,
                        SensitiveValues::Withheld,
                    ),
                    lists: HashMap::new(),
                    echoes: Vec::new(),
                },
                Echoes::Rendered => Refusing {
                    violations,
                    lists: HashMap::new(),
                    echoes: Vec::new(),
                },
                Echoes::Withheld => Refusing {
                    violations: with_withheld_values(violations, input, schema),
                    lists: HashMap::new(),
                    echoes: Vec::new(),
                },
                Echoes::Renderings => {
                    let (violations, echoes) =
                        with_submitted_echoes(violations, input, schema)
                            .into_iter()
                            .unzip();
                    Refusing {
                        violations,
                        lists: HashMap::new(),
                        echoes,
                    }
                }
                Echoes::RenderingsOver(max_positions) => {
                    let (violations, echoes) = with_submitted_echoes_over(
                        violations,
                        input,
                        schema,
                        max_positions,
                    )
                    .into_iter()
                    .unzip();
                    Refusing {
                        violations,
                        lists: HashMap::new(),
                        echoes,
                    }
                }
                Echoes::RenderingsQuotingUpTo(max_echo) => {
                    // The same one walk as `Renderings`, quoting one leaf value up to the
                    // ceiling the service states: every other form is that mode's.
                    let (violations, echoes) = echoed_over(
                        violations,
                        input,
                        schema,
                        MAX_RECORDED_LEAVES,
                        StructureForm::MembersSet,
                        MapForm::Unrendered,
                        max_echo,
                        None,
                    )
                    .into_iter()
                    .unzip();
                    Refusing {
                        violations,
                        lists: HashMap::new(),
                        echoes,
                    }
                }
                Echoes::RenderingsOverRenderingUpToWithholdingSensitive(
                    max_positions,
                    max_render,
                ) => {
                    // The same one walk as `RenderingsOver`, with the ceiling one value's
                    // rendering is kept up to stated by the service and every `@sensitive`
                    // value's rendering withheld: every other form is that mode's.
                    let (violations, echoes) = echoed_over_rendering_up_to(
                        violations,
                        input,
                        schema,
                        max_positions,
                        StructureForm::MembersSet,
                        MapForm::Unrendered,
                        max_render,
                        max_render,
                        SensitiveValues::Withheld,
                        None,
                    )
                    .into_iter()
                    .unzip();
                    Refusing {
                        violations,
                        lists: HashMap::new(),
                        echoes,
                    }
                }
                Echoes::MappedRenderings => {
                    // The lists are only ever READ for a violation found on a list ELEMENT,
                    // so a request that broke no such constraint pays nothing for them.
                    let wanted = violations
                        .iter()
                        .any(|violation| list_of_element(&violation.path).is_some());
                    let lists = if wanted {
                        submitted_lists(input, schema)
                    } else {
                        HashMap::new()
                    };
                    let (violations, echoes) = echoed_over(
                        violations,
                        input,
                        schema,
                        MAX_RECORDED_LEAVES,
                        StructureForm::MembersSet,
                        MapForm::Entries,
                        MAX_RESTORED_ECHO,
                        None,
                    )
                    .into_iter()
                    .unzip();
                    Refusing {
                        violations,
                        lists,
                        echoes,
                    }
                }
                Echoes::MappedRenderingsOver(max_positions) => {
                    // The same one read as `MappedRenderings`, over the position ceiling the
                    // service states: the lists are collected on the same condition and from
                    // the same built input.
                    let wanted = violations
                        .iter()
                        .any(|violation| list_of_element(&violation.path).is_some());
                    let lists = if wanted {
                        submitted_lists(input, schema)
                    } else {
                        HashMap::new()
                    };
                    let (violations, echoes) = echoed_over(
                        violations,
                        input,
                        schema,
                        max_positions,
                        StructureForm::MembersSet,
                        MapForm::Entries,
                        MAX_RESTORED_ECHO,
                        None,
                    )
                    .into_iter()
                    .unzip();
                    Refusing {
                        violations,
                        lists,
                        echoes,
                    }
                }
                Echoes::MappedRenderingsQuotingUpTo(max_echo) => {
                    // The same one read as `MappedRenderings`, quoting one leaf value up to
                    // the ceiling the service states: the lists are collected on the same
                    // condition and from the same built input.
                    mapped_renderings_quoting_up_to(
                        violations,
                        input,
                        schema,
                        max_echo,
                        StructureForm::MembersSet,
                    )
                }
                Echoes::DeclaredMappedRenderingsQuotingUpTo(max_echo, shapes) => {
                    // That same read, with a STRUCTURE rendered over every member its shape
                    // declares: one body serves both, so the two structure forms cannot come
                    // with two spellings of the read itself.
                    mapped_renderings_quoting_up_to(
                        violations,
                        input,
                        schema,
                        max_echo,
                        StructureForm::MembersDeclaredBy(shapes),
                    )
                }
                Echoes::MappedRenderingsRenderingUpTo(max_positions, max_render) => {
                    // The same one read as `MappedRenderingsOver`, keeping a composite's
                    // rendering — and with it the value a clause quotes — up to the ceiling the
                    // service states: the lists are collected on the same condition and from
                    // the same built input.
                    let wanted = violations
                        .iter()
                        .any(|violation| list_of_element(&violation.path).is_some());
                    let lists = if wanted {
                        submitted_lists(input, schema)
                    } else {
                        HashMap::new()
                    };
                    let (violations, echoes) = echoed_over_rendering_up_to(
                        violations,
                        input,
                        schema,
                        max_positions,
                        StructureForm::MembersSet,
                        MapForm::Entries,
                        max_render,
                        max_render,
                        SensitiveValues::Disclosed,
                        None,
                    )
                    .into_iter()
                    .unzip();
                    Refusing {
                        violations,
                        lists,
                        echoes,
                    }
                }
                Echoes::MappedRenderingsPrinting(structures, instants) => {
                    // The same one read as `MappedRenderings`, with the renderings the service
                    // states for a STRUCTURE and for an INSTANT: the lists are collected on the
                    // same condition and from the same built input, and every other form is
                    // that mode's.
                    let wanted = violations
                        .iter()
                        .any(|violation| list_of_element(&violation.path).is_some());
                    let lists = if wanted {
                        submitted_lists(input, schema)
                    } else {
                        HashMap::new()
                    };
                    let (violations, echoes) = echoed_over(
                        violations,
                        input,
                        schema,
                        MAX_RECORDED_LEAVES,
                        structures.form(),
                        MapForm::Entries,
                        MAX_RESTORED_ECHO,
                        Some(instants),
                    )
                    .into_iter()
                    .unzip();
                    Refusing {
                        violations,
                        lists,
                        echoes,
                    }
                }
                Echoes::MappedRenderingsPrintingQuotingUpTo(structures, instants, max_echo) => {
                    // The same one read as `MappedRenderingsPrinting`, quoting one leaf value
                    // up to the ceiling the service states: the lists are collected on the same
                    // condition and from the same built input, and every other form is that
                    // mode's.
                    let wanted = violations
                        .iter()
                        .any(|violation| list_of_element(&violation.path).is_some());
                    let lists = if wanted {
                        submitted_lists(input, schema)
                    } else {
                        HashMap::new()
                    };
                    let (violations, echoes) = echoed_over(
                        violations,
                        input,
                        schema,
                        MAX_RECORDED_LEAVES,
                        structures.form(),
                        MapForm::Entries,
                        max_echo,
                        Some(instants),
                    )
                    .into_iter()
                    .unzip();
                    Refusing {
                        violations,
                        lists,
                        echoes,
                    }
                }
                Echoes::DeclaredRenderingsOver(max_positions) => {
                    let (violations, echoes) = echoed_over(
                        violations,
                        input,
                        schema,
                        max_positions,
                        StructureForm::EveryMemberDeclared,
                        MapForm::Unrendered,
                        MAX_RESTORED_ECHO,
                        None,
                    )
                    .into_iter()
                    .unzip();
                    Refusing {
                        violations,
                        lists: HashMap::new(),
                        echoes,
                    }
                }
                Echoes::DeclaredRenderingsQuotingUpTo(max_positions, max_echo) => {
                    let (violations, echoes) = echoed_over(
                        violations,
                        input,
                        schema,
                        max_positions,
                        StructureForm::EveryMemberDeclared,
                        MapForm::Unrendered,
                        max_echo,
                        None,
                    )
                    .into_iter()
                    .unzip();
                    Refusing {
                        violations,
                        lists: HashMap::new(),
                        echoes,
                    }
                }
                Echoes::DeclaredRenderingsRenderingUpTo(max_positions, max_render) => {
                    let (violations, echoes) = echoed_over_rendering_up_to(
                        violations,
                        input,
                        schema,
                        max_positions,
                        StructureForm::EveryMemberDeclared,
                        MapForm::Unrendered,
                        max_render,
                        max_render,
                        SensitiveValues::Disclosed,
                        None,
                    )
                    .into_iter()
                    .unzip();
                    Refusing {
                        violations,
                        lists: HashMap::new(),
                        echoes,
                    }
                }
                Echoes::DeclaredMappedRenderingsRenderingUpTo(max_positions, max_render) => {
                    let (violations, echoes) = echoed_over_rendering_up_to(
                        violations,
                        input,
                        schema,
                        max_positions,
                        StructureForm::EveryMemberDeclared,
                        MapForm::Entries,
                        max_render,
                        max_render,
                        SensitiveValues::Disclosed,
                        None,
                    )
                    .into_iter()
                    .unzip();
                    Refusing {
                        violations,
                        lists: HashMap::new(),
                        echoes,
                    }
                }
                Echoes::PrintedRenderingsOver(max_positions, printed) => {
                    let (violations, echoes) = echoed_over(
                        violations,
                        input,
                        schema,
                        max_positions,
                        StructureForm::MembersPrinted(printed),
                        MapForm::Unrendered,
                        MAX_RESTORED_ECHO,
                        None,
                    )
                    .into_iter()
                    .unzip();
                    Refusing {
                        violations,
                        lists: HashMap::new(),
                        echoes,
                    }
                }
                Echoes::PrintedRenderingsRedactingOver(max_positions, printed) => {
                    let (echoed, renderings) = echoed_and_rendered_over(
                        violations,
                        input,
                        schema,
                        max_positions,
                        StructureForm::MembersPrinted(printed),
                        MapForm::Unrendered,
                        MAX_RESTORED_ECHO,
                        MAX_RESTORED_ECHO,
                        SensitiveValues::Redacted,
                        None,
                    );
                    let (violations, echoes) = echoed.into_iter().unzip();
                    Refusing {
                        violations,
                        lists: rendered_positions(renderings),
                        echoes,
                    }
                }
                Echoes::PrintedMappedRenderingsRedactingOver(max_positions, printed) => {
                    // The same one read as `PrintedRenderingsRedactingOver`, with a MAP
                    // rendered as the entries it holds: every other form, bound and
                    // rendering is that mode's.
                    let (echoed, renderings) = echoed_and_rendered_over(
                        violations,
                        input,
                        schema,
                        max_positions,
                        StructureForm::MembersPrinted(printed),
                        MapForm::Entries,
                        MAX_RESTORED_ECHO,
                        MAX_RESTORED_ECHO,
                        SensitiveValues::Redacted,
                        None,
                    );
                    let (violations, echoes) = echoed.into_iter().unzip();
                    Refusing {
                        violations,
                        lists: rendered_positions(renderings),
                        echoes,
                    }
                }
                Echoes::PrintedMappedRenderingsRedactingQuotingUpTo(
                    max_positions,
                    printed,
                    max_quoted,
                ) => {
                    // The same one read as `PrintedMappedRenderingsRedactingOver`, with the
                    // ceiling one QUOTED value is kept up to stated by the caller — the
                    // composite's rendering and the value a clause restores from it alike:
                    // every other form, bound and rendering is that mode's.
                    let (echoed, renderings) = echoed_and_rendered_over(
                        violations,
                        input,
                        schema,
                        max_positions,
                        StructureForm::MembersPrinted(printed),
                        MapForm::Entries,
                        max_quoted,
                        max_quoted,
                        SensitiveValues::Redacted,
                        None,
                    );
                    let (violations, echoes) = echoed.into_iter().unzip();
                    Refusing {
                        violations,
                        lists: rendered_positions(renderings),
                        echoes,
                    }
                }
                Echoes::SubmittedWithLists => {
                    // The lists are only ever READ for a violation found on a list
                    // ELEMENT, so a request that broke no such constraint — which is every
                    // request that satisfies the model — pays nothing for them.
                    let wanted = violations
                        .iter()
                        .any(|violation| list_of_element(&violation.path).is_some());
                    Refusing {
                        violations: with_submitted_values(violations, input, schema),
                        lists: if wanted {
                            submitted_lists(input, schema)
                        } else {
                            HashMap::new()
                        },
                        echoes: Vec::new(),
                    }
                }
                Echoes::SubmittedWithListsWithholdingSensitive => {
                    // The lists are read on the same condition as `SubmittedWithLists` and
                    // from the same built input; the only difference is that the value of a
                    // `@sensitive` member stays withheld on the violation, which is what the
                    // clause builder of a service that states such a member and its
                    // requirement alone reads.
                    let wanted = violations
                        .iter()
                        .any(|violation| list_of_element(&violation.path).is_some());
                    Refusing {
                        violations: submitted_values_up_to(
                            violations,
                            input,
                            schema,
                            MAX_RESTORED_ECHO,
                            SensitiveValues::Withheld,
                        ),
                        lists: if wanted {
                            submitted_lists(input, schema)
                        } else {
                            HashMap::new()
                        },
                        echoes: Vec::new(),
                    }
                }
                Echoes::ShapedRenderingsOver(max_positions, shapes) => {
                    let (violations, echoes) = echoed_over_withholding_sensitive(
                        violations,
                        input,
                        schema,
                        max_positions,
                        StructureForm::MembersDeclaredBy(shapes),
                        MapForm::Entries,
                        MAX_RESTORED_ECHO,
                    )
                    .into_iter()
                    .unzip();
                    Refusing {
                        violations,
                        lists: HashMap::new(),
                        echoes,
                    }
                }
                Echoes::SubmittedWithListsEchoed => {
                    // The lists are read on the same condition as
                    // `SubmittedWithLists`, and the violations are restored exactly as
                    // that mode restores them: only the ECHOES are collected on top, so
                    // a service that reads them words every clause the same way it did
                    // without them.
                    let wanted = violations
                        .iter()
                        .any(|violation| list_of_element(&violation.path).is_some());
                    let echoes = with_submitted_echoes(violations.clone(), input, schema)
                        .into_iter()
                        .map(|(_, echo)| echo)
                        .collect();
                    Refusing {
                        violations: with_submitted_values(violations, input, schema),
                        lists: if wanted {
                            submitted_lists(input, schema)
                        } else {
                            HashMap::new()
                        },
                        echoes,
                    }
                }
                Echoes::SubmittedWithRenderedCollectionsOver(
                    max_positions,
                    structures,
                    instants,
                ) => {
                    // The collections are only ever READ for a clause about one: a
                    // constraint a list's ELEMENT broke, which AWS states at the list, or a
                    // collection member's own `@length`, whose stored echo is the walk's own
                    // count of what it held. Every other refusal — which is every request
                    // that satisfies the model — pays nothing for them.
                    let wanted = violations.iter().any(|violation| {
                        list_of_element(&violation.path).is_some()
                            || violation
                                .value
                                .as_deref()
                                .is_some_and(|stored| collection_count(stored).is_some())
                    });
                    let lists = if wanted {
                        rendered_positions(renderings_in(
                            input,
                            schema,
                            max_positions,
                            structures.form(),
                            MapForm::Unrendered,
                            MAX_RESTORED_ECHO,
                            MAX_RESTORED_ECHO,
                            SensitiveValues::Withheld,
                            Some(instants),
                            None,
                            // Only the collections: this map is read by the member path a
                            // clause about a COLLECTION is stated at, and the renderings of
                            // a long collection's own elements would otherwise spend the
                            // bytes the walk may hold before that collection is recorded.
                            RecordedPositions::CollectionsOnly,
                        ))
                    } else {
                        HashMap::new()
                    };
                    Refusing {
                        violations: with_submitted_values(violations, input, schema),
                        lists,
                        echoes: Vec::new(),
                    }
                }
                Echoes::SubmittedWithRenderedCollectionsEchoedUpTo(
                    max_positions,
                    max_echo,
                    structures,
                    instants,
                    floats,
                ) => {
                    // The collections are read on the same condition as
                    // `SubmittedWithRenderedCollectionsOver` and from the same built input,
                    // with a MAP rendered as its entries and a floating-point value in the
                    // form the service prints one, so a clause about a collection of
                    // structures quotes every member of them.
                    let wanted = violations.iter().any(|violation| {
                        list_of_element(&violation.path).is_some()
                            || violation
                                .value
                                .as_deref()
                                .is_some_and(|stored| collection_count(stored).is_some())
                    });
                    let lists = if wanted {
                        rendered_positions(renderings_in(
                            input,
                            schema,
                            max_positions,
                            structures.form(),
                            MapForm::Entries,
                            max_echo,
                            max_echo,
                            SensitiveValues::Withheld,
                            Some(instants),
                            Some(floats),
                            // Only the collections, for the reason
                            // `SubmittedWithRenderedCollectionsOver` states: this map is read
                            // by the member path a clause about a COLLECTION is stated at.
                            RecordedPositions::CollectionsOnly,
                        ))
                    } else {
                        HashMap::new()
                    };
                    let echoes = with_submitted_echoes(violations.clone(), input, schema)
                        .into_iter()
                        .map(|(_, echo)| echo)
                        .collect();
                    Refusing {
                        violations: submitted_values_up_to(
                            violations,
                            input,
                            schema,
                            max_echo,
                            // The value of a `@sensitive` member stays withheld: this
                            // service's clause states the member and the requirement alone
                            // for one, and reads the flag to know it.
                            SensitiveValues::Withheld,
                        ),
                        lists,
                        echoes,
                    }
                }
                Echoes::SubmittedWithDeclaredCollectionsRedactingOver(max_positions) => {
                    // The collections are read on the same condition as
                    // `SubmittedWithRenderedCollectionsOver` and from the same built input,
                    // with a MAP rendered as its entries, a structure over every member its
                    // shape declares, and the marker in place of a `@sensitive` value — so a
                    // collection carrying one is quoted element for element rather than not
                    // at all. A MAP's own summary counts as a clause about a collection here,
                    // since this mode renders one.
                    let wanted = violations.iter().any(|violation| {
                        list_of_element(&violation.path).is_some()
                            || violation
                                .value
                                .as_deref()
                                .is_some_and(summarises_a_collection)
                    });
                    let lists = if wanted {
                        rendered_positions(renderings_in(
                            input,
                            schema,
                            max_positions,
                            StructureForm::EveryMemberDeclared,
                            MapForm::Entries,
                            MAX_RESTORED_ECHO,
                            MAX_RESTORED_ECHO,
                            SensitiveValues::Redacted,
                            None,
                            None,
                            // Only the collections, for the reason
                            // `SubmittedWithRenderedCollectionsOver` states: this map is read
                            // by the member path a clause about a COLLECTION is stated at.
                            RecordedPositions::CollectionsOnly,
                        ))
                    } else {
                        HashMap::new()
                    };
                    Refusing {
                        violations: submitted_values_up_to(
                            violations,
                            input,
                            schema,
                            MAX_RESTORED_ECHO,
                            // The value of a `@sensitive` member stays withheld on the
                            // violation itself: the clause about that member states the
                            // member and the requirement alone, and reads the flag to know it.
                            SensitiveValues::Withheld,
                        ),
                        lists,
                        echoes: Vec::new(),
                    }
                }
                Echoes::SubmittedWithListsUpTo(max_echo) => {
                    // The same one read as `SubmittedWithLists`, under the service's own
                    // quoting ceiling: the lists are collected on the same condition and
                    // from the same built input.
                    let wanted = violations
                        .iter()
                        .any(|violation| list_of_element(&violation.path).is_some());
                    Refusing {
                        violations: with_submitted_values_up_to(
                            violations,
                            input,
                            schema,
                            max_echo,
                        ),
                        lists: if wanted {
                            submitted_lists(input, schema)
                        } else {
                            HashMap::new()
                        },
                        echoes: Vec::new(),
                    }
                }
                Echoes::SubmittedWithListsWithholdingSensitiveUpTo(max_echo) => {
                    // `SubmittedWithListsUpTo` under the service's own quoting ceiling, with the
                    // value of a `@sensitive` member left withheld on the violation.
                    let wanted = violations
                        .iter()
                        .any(|violation| list_of_element(&violation.path).is_some());
                    Refusing {
                        violations: submitted_values_up_to(
                            violations,
                            input,
                            schema,
                            max_echo,
                            SensitiveValues::Withheld,
                        ),
                        lists: if wanted {
                            submitted_lists(input, schema)
                        } else {
                            HashMap::new()
                        },
                        echoes: Vec::new(),
                    }
                }
            }
}

/// The read both quoting modes of the MAPPED renderings run — `MappedRenderingsQuotingUpTo`
/// and `DeclaredMappedRenderingsQuotingUpTo` — over the structure form each states.
///
/// One body for both, rather than one per mode: this crate is linked into every service and
/// into the one test binary that links them all, so a second spelling of this walk is a
/// second copy of it in every one of those links.
///
/// The lists are only ever READ for a violation found on a list ELEMENT, so a request that
/// broke no such constraint pays nothing for them.
fn mapped_renderings_quoting_up_to(
    violations: Vec<Violation>,
    input: &dyn SerializableStruct,
    schema: &Schema,
    max_echo: usize,
    structures: StructureForm,
) -> Refusing {
    let wanted = violations
        .iter()
        .any(|violation| list_of_element(&violation.path).is_some());
    let lists = if wanted {
        submitted_lists(input, schema)
    } else {
        HashMap::new()
    };
    let (violations, echoes) = echoed_over(
        violations,
        input,
        schema,
        MAX_RECORDED_LEAVES,
        structures,
        MapForm::Entries,
        max_echo,
        None,
    )
    .into_iter()
    .unzip();
    Refusing {
        violations,
        lists,
        echoes,
    }
}
