// SPDX-License-Identifier: CC0-1.0

//! What an entity's details may hold: the FORM and bounds each value reported by
//! a per-type summary member satisfies, the tables naming them per entity type,
//! and the `ErrorDetail`s a change carrying a value outside one answers with.

use super::*;

/// The characters the `@pattern` of a shape a summary member targets admits.
///
/// A pattern is a statement about the FORM of a value, so each variant is one
/// such form, named after the shapes that declare it; a value is judged against
/// every form the members reporting it declare, beside the `@length` of their
/// targets ([`DetailContract`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetailSyntax {
    /// `^(.)+$`, the pattern of every title, name and free-text member of the
    /// per-type summaries: one or more characters, none of them a line break
    /// (`.` matches no line terminator).
    OneLine,
    /// `EntityNameString`'s `^\S+[\S\s]*$`: a value whose first character is a
    /// `\S`, the complement of the `\s` class this crate reads as the ASCII
    /// whitespace characters (the `pattern_classes` module) — so a value
    /// starting with a separator OUTSIDE that class takes this form, as the
    /// pattern admits.
    NonBlankStart,
    /// `^\d{12}$`, the pattern of every account-id member: exactly that many
    /// digits, the count being the `@length` of the shape that declares it —
    /// the count this form itself judges a value against ([`counted`]).
    Digits(usize),
    /// [`ENTITY_ID_PATTERN`], the pattern of every id member a seller or the
    /// catalog assigns.
    Id,
    /// `ResourceId`'s `^[\w\-]+$`: one or more word characters (an ASCII
    /// letter, digit or underscore, as `\w` stands for in the regular
    /// expressions a `@pattern` is — the `pattern_classes` module) or hyphens.
    Word,
    /// The same form behind a fixed prefix, as `OfferSetIdString`'s
    /// `^offerset-[a-zA-Z0-9][.a-zA-Z0-9/-]+[a-zA-Z0-9]$` declares it.
    PrefixedId(&'static str),
    /// A fixed prefix followed by exactly that many alphanumerics, as
    /// `OfferSubsidiaryAuthorizationIdString`'s
    /// `^subauthz-[a-zA-Z0-9]{13}$` declares it.
    PrefixedCode(&'static str, usize),
    /// `DateTimeISO8601`'s pattern: the 20-character instant [`is_iso8601`]
    /// judges.
    Instant,
}

impl DetailSyntax {
    /// Whether `value` takes this form.
    pub(super) fn admits(self, value: &str) -> bool {
        match self {
            Self::OneLine => !value.is_empty() && !value.chars().any(is_line_break),
            Self::NonBlankStart => value.chars().next().is_some_and(is_non_space),
            Self::Digits(count) => counted(value, count, |c| c.is_ascii_digit()),
            Self::Id => is_entity_id(value),
            Self::Word => {
                !value.is_empty() && value.chars().all(|c| is_word(c) || c == '-')
            }
            Self::PrefixedId(prefix) => value.strip_prefix(prefix).is_some_and(is_entity_id),
            Self::PrefixedCode(prefix, count) => value
                .strip_prefix(prefix)
                .is_some_and(|code| counted(code, count, |c| c.is_ascii_alphanumeric())),
            Self::Instant => is_iso8601(value),
        }
    }

    /// The `@pattern` this form is, as the model writes it — which is what a
    /// refusal quotes back, as every other syntax this service refuses a value
    /// against is quoted back ([`ENTITY_ID_PATTERN`]).
    pub(super) fn pattern(self) -> String {
        match self {
            Self::OneLine => "^(.)+$".to_string(),
            Self::NonBlankStart => r"^\S+[\S\s]*$".to_string(),
            Self::Digits(count) => format!(r"^\d{{{count}}}$"),
            Self::Id => ENTITY_ID_PATTERN.to_string(),
            Self::Word => RESOURCE_ID_PATTERN.to_string(),
            Self::PrefixedId(prefix) => {
                format!("^{prefix}{}", ENTITY_ID_PATTERN.trim_start_matches('^'))
            }
            Self::PrefixedCode(prefix, count) => {
                format!("^{prefix}[a-zA-Z0-9]{{{count}}}$")
            }
            Self::Instant => DATE_TIME_PATTERN.to_string(),
        }
    }
}

/// Whether `value` is exactly `count` characters, each one `admitted`: the
/// counted repetition every `{n}` quantifier of a [`DetailSyntax`] pattern
/// states, which is what each form carrying a count is judged by — so the count
/// a form reports in [`DetailSyntax::pattern`] is the count it enforces.
pub(super) fn counted(value: &str, count: usize, admitted: impl Fn(char) -> bool) -> bool {
    value.chars().count() == count && value.chars().all(admitted)
}

/// `text` as a single-line value carries it: every line terminator
/// ([`is_line_break`]) written as the escape sequence that stands for it, and
/// every other character left as sent.
///
/// A sentence this service builds around a SUBMITTED value is carried by a
/// member whose shape declares `@pattern("^(.)+$")` —
/// `ExceptionMessageContent` on a `ValidationException$Message` and an
/// `ErrorDetail$ErrorMessage`, `BatchDescribeErrorMessageContent` on a
/// `BatchDescribeErrorDetail$ErrorMessage` — which admits no line terminator,
/// so a value carrying one is quoted ESCAPED rather than spliced in raw. The
/// escapes are the ones JSON writes, which is how [`quoted`] already renders
/// the value it quotes, so both quoting paths show the same value the same way.
pub(super) fn one_line(text: &str) -> String {
    if !text.chars().any(is_line_break) {
        return text.to_string();
    }
    let mut single = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\n' => single.push_str("\\n"),
            '\r' => single.push_str("\\r"),
            c if is_line_break(c) => single.push_str(&format!("\\u{:04x}", c as u32)),
            c => single.push(c),
        }
    }
    single
}

/// `DateTimeISO8601`'s `@pattern`, quoted in a refusal of a value outside it.
pub const DATE_TIME_PATTERN: &str = r"^([\d]{4})\-(1[0-2]|0[1-9])\-(3[01]|0[1-9]|[12][\d])T(2[0-3]|[01][\d]):([0-5][\d]):([0-5][\d])Z$";

/// What one details member may hold, as the model declares it on the
/// `EntitySummary` member that REPORTS that value: the enum's values, or the
/// `@length` and `@pattern`s of the string shapes it targets.
#[derive(Debug, Clone, Copy)]
pub struct DetailContract {
    /// The values the target ENUMERATES, and `&[]` when the target is a string
    /// shape bounded by a length and a pattern instead.
    pub(super) values: &'static [&'static str],
    /// The target's `@length(min, max)`, in characters. Unused for an
    /// enumerated member, whose contract is its value set.
    pub(super) length: (usize, usize),
    /// Every `@pattern` the value satisfies: the one its own target declares,
    /// and the one of any other member reporting the same value.
    pub(super) syntax: &'static [DetailSyntax],
    /// `Some(max)` when the summary member is a LIST of such values, carrying
    /// that list's own `@length(max)`.
    pub(super) items: Option<usize>,
}

impl DetailContract {
    /// Whether `value`, as a details member holds it, is one this member may
    /// report: a list member one list of admitted values, and every other
    /// member one admitted string.
    pub(super) fn admits(&self, value: &Value) -> bool {
        match self.items {
            Some(max) => value.as_array().is_some_and(|items| {
                items.len() <= max
                    && items
                        .iter()
                        .all(|item| item.as_str().is_some_and(|text| self.admits_text(text)))
            }),
            None => value.as_str().is_some_and(|text| self.admits_text(text)),
        }
    }

    /// Whether the string `value` is one this member may report.
    pub(super) fn admits_text(&self, value: &str) -> bool {
        if !self.values.is_empty() {
            return self.values.contains(&value);
        }
        let (min, max) = self.length;
        (min..=max).contains(&value.chars().count())
            && self.syntax.iter().all(|form| form.admits(value))
    }

    /// What this member accepts, as a refusal states it: the published set, or
    /// the length and the pattern(s) the value has to satisfy.
    pub(super) fn accepts(&self) -> String {
        match self.items {
            Some(max) => format!(
                "a list of at most {max} values, each {}",
                self.accepts_value()
            ),
            None => self.accepts_value(),
        }
    }

    /// The same sentence for ONE value of the member, which is the whole of it
    /// for every member that is not a list.
    pub(super) fn accepts_value(&self) -> String {
        if !self.values.is_empty() {
            return format!("one of {:?}", self.values);
        }
        let (min, max) = self.length;
        let length = if min == max {
            format!("{min} characters")
        } else {
            format!("{min} to {max} characters")
        };
        if self.syntax.is_empty() {
            // A member the model bounds by `@length` alone ([`bounded`]) has no
            // syntax to state.
            return length;
        }
        let patterns: Vec<String> = self.syntax.iter().map(|form| form.pattern()).collect();
        format!("{length} matching {}", patterns.join(" and "))
    }
}

/// The contract of a member whose target ENUMERATES its values.
pub(super) const fn choice(values: &'static [&'static str]) -> DetailContract {
    DetailContract {
        values,
        length: (0, 0),
        syntax: &[],
        items: None,
    }
}

/// The contract of a member targeting a string of one to `max` characters on a
/// single line (`@length(min: 1, max)` with `@pattern("^(.)+$")`).
pub(super) const fn text(max: usize) -> DetailContract {
    DetailContract {
        values: &[],
        length: (1, max),
        syntax: &[DetailSyntax::OneLine],
        items: None,
    }
}

/// The contract of a member targeting a string the model bounds by LENGTH
/// alone: `@length(min: 1, max)` with no `@pattern` beside it, so the value's
/// characters are unconstrained.
pub(super) const fn bounded(max: usize) -> DetailContract {
    DetailContract {
        values: &[],
        length: (1, max),
        syntax: &[],
        items: None,
    }
}

/// The contract of a member targeting an id of at most `max` characters
/// ([`ENTITY_ID_PATTERN`]).
pub(super) const fn id(max: usize) -> DetailContract {
    DetailContract {
        values: &[],
        length: (1, max),
        syntax: &[DetailSyntax::Id],
        items: None,
    }
}

/// The contract of a member that is a LIST of at most `max_items` values, each
/// one `of`.
pub(super) const fn list(of: DetailContract, max_items: usize) -> DetailContract {
    DetailContract {
        values: of.values,
        length: of.length,
        syntax: of.syntax,
        items: Some(max_items),
    }
}

/// The contract of a member targeting `DateTimeISO8601`: `@length(20, 20)` and
/// that shape's pattern.
pub(super) const INSTANT: DetailContract = DetailContract {
    values: &[],
    length: (20, 20),
    syntax: &[DetailSyntax::Instant],
    items: None,
};

/// The contract of a member targeting an account id: `@length(12, 12)` and
/// `^\d{12}$`.
pub(super) const ACCOUNT_ID: DetailContract = DetailContract {
    values: &[],
    length: (ACCOUNT_ID_DIGITS, ACCOUNT_ID_DIGITS),
    syntax: &[DetailSyntax::Digits(ACCOUNT_ID_DIGITS)],
    items: None,
};

/// The `@length(12, 12)` of every account-id member, which is also the count
/// its `^\d{12}$` states and enforces ([`DetailSyntax::Digits`]).
pub(super) const ACCOUNT_ID_DIGITS: usize = 12;

/// The contract of `OfferSummary$OfferSetId`: `OfferSetIdString`'s
/// `@length(min: 1, max: 50)` and its prefixed-id pattern.
pub(super) const OFFER_SET_ID: DetailContract = DetailContract {
    values: &[],
    length: (1, 50),
    syntax: &[DetailSyntax::PrefixedId(OFFER_SET_ID_PREFIX)],
    items: None,
};

/// The contract of `OfferSummary$SubsidiaryAuthorizationId`:
/// `OfferSubsidiaryAuthorizationIdString`'s `@length(min: 1, max: 22)` and its
/// own pattern, which its doc states in words as well ("the ID begins with
/// `subauthz-` followed by 13 alphanumeric characters").
pub(super) const SUBSIDIARY_AUTHORIZATION_ID: DetailContract = DetailContract {
    values: &[],
    length: (1, 22),
    syntax: &[DetailSyntax::PrefixedCode(
        SUBSIDIARY_AUTHORIZATION_ID_PREFIX,
        SUBSIDIARY_AUTHORIZATION_ID_DIGITS,
    )],
    items: None,
};

/// `ResourceId`'s `@pattern`, quoted in a refusal of a value outside it.
pub const RESOURCE_ID_PATTERN: &str = r"^[\w\-]+$";

/// The `@length(max)` of `ResourceId`, the shape every member reporting or
/// selecting by a delivery-option id targets.
pub(super) const RESOURCE_ID_MAX: usize = 255;

/// The contract of a delivery-option id: `ResourceId`'s
/// `@length(min: 1, max: 255)` and its [`RESOURCE_ID_PATTERN`], which is what
/// `AMISecuritySummary$DeliveryOptionId` and
/// `ContainerSecuritySummary$DeliveryOptionId` report such an id through and
/// what `AMISecurityFilters$DeliveryOptionId` and
/// `ContainerSecurityFilters$DeliveryOptionId` select by.
pub const DELIVERY_OPTION_ID: DetailContract = DetailContract {
    values: &[],
    length: (1, RESOURCE_ID_MAX),
    syntax: &[DetailSyntax::Word],
    items: None,
};

/// The members `OfferSummary` reports besides the entity's `Name`, each with
/// the contract its own target declares
/// (`smithy_query(query="shape", shape="OfferSummary")`).
///
/// An ENUMERATED member's contract is the value set of the enum the model has it
/// target, and that set is taken from the enum itself — the
/// `<EnumName>_VALUES` constant `crate::ops::types` renders from the model — so a
/// value the model publishes is admitted here without this table restating it.
/// A set stated twice is a set that can be stated two ways, which is what a
/// refreshed model does to a hand-written copy of one.
pub(super) const OFFER_SUMMARY_MEMBERS: &[(&str, DetailContract)] = &[
    ("ProductId", text(255)),
    ("ResaleAuthorizationId", id(255)),
    ("SubsidiaryAuthorizationId", SUBSIDIARY_AUTHORIZATION_ID),
    ("ReleaseDate", INSTANT),
    ("AvailabilityEndDate", INSTANT),
    ("BuyerAccounts", list(ACCOUNT_ID, 26)),
    ("State", choice(OFFER_STATE_STRING_VALUES)),
    ("Targeting", list(choice(OFFER_TARGETING_STRING_VALUES), 4)),
    ("OfferSetId", OFFER_SET_ID),
    ("TargetAgreementId", text(64)),
    (
        "TargetAgreementIntent",
        choice(OFFER_TARGET_AGREEMENT_INTENT_STRING_VALUES),
    ),
    (
        "CreatedBySource",
        choice(OFFER_CREATED_BY_SOURCE_STRING_VALUES),
    ),
];

/// The same for `PrincipalOfferSummary`
/// (`smithy_query(query="shape", shape="PrincipalOfferSummary")`).
pub(super) const PRINCIPAL_OFFER_SUMMARY_MEMBERS: &[(&str, DetailContract)] = &[
    ("ReleaseDate", INSTANT),
    ("AvailabilityEndDate", INSTANT),
    ("BuyerAccounts", list(ACCOUNT_ID, 26)),
    ("State", choice(PRINCIPAL_OFFER_STATE_STRING_VALUES)),
    ("TargetAgreementId", text(64)),
    (
        "TargetAgreementIntent",
        choice(PRINCIPAL_OFFER_TARGET_AGREEMENT_INTENT_STRING_VALUES),
    ),
    (
        "AcceptanceStrategy",
        choice(PRINCIPAL_OFFER_ACCEPTANCE_STRATEGY_STRING_VALUES),
    ),
];

/// The same for `OfferSetSummary`
/// (`smithy_query(query="shape", shape="OfferSetSummary")`).
pub(super) const OFFER_SET_SUMMARY_MEMBERS: &[(&str, DetailContract)] = &[
    ("State", choice(OFFER_SET_STATE_STRING_VALUES)),
    ("ReleaseDate", INSTANT),
    ("AssociatedOfferIds", list(id(255), 10)),
    ("SolutionId", id(50)),
];

/// The same for `ResaleAuthorizationSummary`
/// (`smithy_query(query="shape", shape="ResaleAuthorizationSummary")`).
pub(super) const RESALE_AUTHORIZATION_SUMMARY_MEMBERS: &[(&str, DetailContract)] = &[
    ("ProductId", text(255)),
    ("ProductName", text(255)),
    ("ManufacturerAccountId", ACCOUNT_ID),
    ("ManufacturerLegalName", text(255)),
    ("ResellerAccountID", ACCOUNT_ID),
    ("ResellerLegalName", text(255)),
    ("Status", choice(RESALE_AUTHORIZATION_STATUS_STRING_VALUES)),
    ("OfferExtendedStatus", text(255)),
    ("CreatedDate", INSTANT),
    ("AvailabilityEndDate", INSTANT),
    (
        "ResellerRole",
        choice(RESALE_AUTHORIZATION_RESELLER_ROLE_STRING_VALUES),
    ),
    ("SourceAuthorization", text(255)),
    ("IssuerAccountId", ACCOUNT_ID),
];

/// The same for `ExpressPrivateOfferConfigurationSummary`
/// (`smithy_query(query="shape",
/// shape="ExpressPrivateOfferConfigurationSummary")`).
pub(super) const EXPRESS_PRIVATE_OFFER_CONFIGURATION_SUMMARY_MEMBERS: &[(&str, DetailContract)] = &[
    ("ProductId", id(255)),
    (
        "State",
        choice(EXPRESS_PRIVATE_OFFER_CONFIGURATION_STATE_STRING_VALUES),
    ),
];

/// The same for `SubsidiaryAuthorizationSummary`
/// (`smithy_query(query="shape", shape="SubsidiaryAuthorizationSummary")`).
///
/// FOUR of its members target a string shape the model bounds by LENGTH alone,
/// declaring no `@pattern` beside it — `Name` (`@length(1, 255)`), `Status`
/// (`@length(1, 64)`), `ResourceId` and `ResourceName` (`@length(1, 255)`) — and
/// a member's contract is everything the model says about the value it reports,
/// not its own target's constraints alone, so the four are contracted three
/// ways:
///
/// - `ResourceId` and `ResourceName` are reported by no other member and their
///   doc publishes no value set, so nothing bounds them beyond their target's
///   `@length` and [`bounded`] is their whole contract: any characters, up to
///   that many of them.
/// - `Status`'s own doc publishes its values ("Valid values are: `Draft` …
///   `Active` … `Restricted`"), the set the enum a
///   `SubsidiaryAuthorizationFilters$Status` selects through publishes as well
///   ([`SUBSIDIARY_AUTHORIZATION_STATUS_STRING_VALUES`], off
///   `SubsidiaryAuthorizationStatusString`), so that set is its contract
///   ([`choice`], which judges the value against the set and not against the
///   `@length` its plain-string target also carries).
/// - `Name` is not in this table at all, because every type reports that value
///   through `EntitySummary$Name` too: it is bounded by
///   [`entity_name_contract`], which for a type outside both
///   [`NAMED_ENTITY_TYPES`] and [`PRODUCT_ENTITY_TYPES`] — the types whose own
///   summary names the entity's name — is `EntityNameString`'s own `@length`
///   ([`ENTITY_NAME_MAX`]) and its
///   [`DetailSyntax::NonBlankStart`] — the one `@pattern` a value reported here
///   satisfies without its own target declaring it.
///
/// The two members whose target DOES declare a `@pattern` carry it:
/// `SubsidiaryAccountId` (`^[0-9]{12}$`) and `CreatedDate` (`DateTimeISO8601`'s
/// instant).
pub(super) const SUBSIDIARY_AUTHORIZATION_SUMMARY_MEMBERS: &[(&str, DetailContract)] = &[
    (
        "Status",
        choice(SUBSIDIARY_AUTHORIZATION_STATUS_STRING_VALUES),
    ),
    ("ResourceId", bounded(255)),
    ("ResourceName", bounded(255)),
    ("SubsidiaryAccountId", ACCOUNT_ID),
    ("CreatedDate", INSTANT),
];

/// The details members the per-type summary of `entity_type` reports, each with
/// the contract the model declares for the summary member that reports it.
///
/// The five `*ProductSummary` shapes report only the entity's name and its
/// visibility, which [`entity_name_contract`] and
/// [`entity_visibility_contract`] bound per type, so a product type names
/// nothing further here — and neither does a type whose summary the model does
/// not declare ([`SHAPED_ENTITY_TYPES`]).
pub(super) fn summary_member_contracts(entity_type: &str) -> &'static [(&'static str, DetailContract)] {
    match entity_type {
        "Offer" => OFFER_SUMMARY_MEMBERS,
        "OfferSet" => OFFER_SET_SUMMARY_MEMBERS,
        "PrincipalOffer" => PRINCIPAL_OFFER_SUMMARY_MEMBERS,
        "ResaleAuthorization" => RESALE_AUTHORIZATION_SUMMARY_MEMBERS,
        "ExpressPrivateOfferConfiguration" => {
            EXPRESS_PRIVATE_OFFER_CONFIGURATION_SUMMARY_MEMBERS
        }
        "SubsidiaryAuthorization" => SUBSIDIARY_AUTHORIZATION_SUMMARY_MEMBERS,
        _ => &[],
    }
}

/// The contract the model declares for the member `member` of the per-type
/// summary of an entity of `entity_type`, and `None` when that summary reports
/// no member of that name.
pub(super) fn summary_member_contract(entity_type: &str, member: &str) -> Option<DetailContract> {
    summary_member_contracts(entity_type)
        .iter()
        .find(|(declared, _)| *declared == member)
        .map(|(_, contract)| *contract)
}

/// The `@length(max)` of `EntityNameString`, the shape `EntitySummary$Name`
/// targets for an entity of any type.
pub(super) const ENTITY_NAME_MAX: usize = 255;

/// The `@length(max)` of `OfferNameString`, `OfferSetNameString` and
/// `PrincipalOfferNameString`, the per-type name members the model bounds more
/// tightly than `EntityNameString` does.
pub(super) const OFFER_NAME_MAX: usize = 150;

/// The entity types whose own summary names the entity's name, as
/// `ProductTitle` or as `Name` — the types whose name satisfies a per-type
/// `@pattern("^(.)+$")` beside `EntityNameString`'s own.
///
/// Read off `EntitySummary`'s per-type summary members: the five product
/// summaries name `ProductTitle` ([`PRODUCT_ENTITY_TYPES`]) and four more name
/// `Name`. `ExpressPrivateOfferConfigurationSummary` names neither, so an
/// entity of that type reports its name only through the common member — and so
/// does an entity whose per-type name member declares no pattern beside
/// `EntityNameString`'s (`SubsidiaryAuthorizationSummary$Name` targets a shape
/// bounded by `@length` alone), since there is no further syntax to satisfy.
pub(super) const NAMED_ENTITY_TYPES: &[&str] = &[
    "Offer",
    "OfferSet",
    "PrincipalOffer",
    "ResaleAuthorization",
];

/// The contract the value an entity's `Name` is read from
/// ([`ENTITY_NAME_DETAIL_MEMBERS`]) has to satisfy for an entity of
/// `entity_type`.
///
/// One value is reported by two members: `EntitySummary$Name` reports it for
/// every type (`EntityNameString`: one to [`ENTITY_NAME_MAX`] characters whose
/// first is a `\S` — [`DetailSyntax::NonBlankStart`]), and the summary of a type that names it reports
/// the same value under its own member — so the value has to satisfy BOTH, and
/// this contract is their intersection. `OfferNameString`, `OfferSetNameString`
/// and `PrincipalOfferNameString` bound it at [`OFFER_NAME_MAX`]; every other
/// per-type name member (`AmiProductTitleString` and the four product titles
/// beside it, `ResaleAuthorizationNameString`) carries the same max as
/// `EntityNameString`.
pub fn entity_name_contract(entity_type: &str) -> DetailContract {
    /// `EntityNameString`'s pattern with the per-type member's beside it.
    const NAMED: &[DetailSyntax] = &[DetailSyntax::OneLine, DetailSyntax::NonBlankStart];
    /// `EntityNameString`'s pattern alone.
    const COMMON: &[DetailSyntax] = &[DetailSyntax::NonBlankStart];

    let max = match entity_type {
        "Offer" | "OfferSet" | "PrincipalOffer" => OFFER_NAME_MAX,
        _ => ENTITY_NAME_MAX,
    };
    let names_its_own = PRODUCT_ENTITY_TYPES.contains(&entity_type)
        || NAMED_ENTITY_TYPES.contains(&entity_type);
    DetailContract {
        values: &[],
        length: (1, max),
        syntax: if names_its_own { NAMED } else { COMMON },
        items: None,
    }
}

/// The `ErrorDetail`s applying a change to an entity of `entity_type` finds
/// among the details members the catalog READS.
///
/// The members of a change's details belong to its change type, which the model
/// declares no shape for, so what the catalog can judge is what it reads — and
/// it reads a member to REPORT it, so the contract each one is judged against is
/// the one the model declares for the `EntitySummary` member that reports that
/// value: the published set of an enumerated member, and the `@length` and
/// `@pattern` of a member targeting a string shape. A member an entity's `Name`
/// is read from ([`ENTITY_NAME_DETAIL_MEMBERS`] — the one this type names it
/// under, [`entity_name_detail_member`], and the one another type does, which a
/// change may carry just as well) is bounded by [`entity_name_contract`], the
/// member its `Visibility` comes from ([`ENTITY_VISIBILITY_DETAIL_MEMBER`]) by
/// the values the `*VisibilityString` enum of the entity's own type publishes
/// ([`entity_visibility_contract`]), and every member the listed entity's
/// per-type summary reports by
/// [`summary_member_contracts`]. A member NO summary reports is carried into
/// the entity's details untouched and reported only inside the opaque `Details`
/// document, so nothing here judges it.
///
/// A value NESTED inside a details member is judged the same way when the
/// catalog reads it out to report it: the id of a submitted delivery option
/// ([`delivery_option_id_defects`]) is reported by `FrameworkSummary`, so it is
/// held to the contract that member declares for it.
pub fn details_defects(entity_type: &str, details: Option<&Value>) -> Vec<ErrorDetail> {
    let mut defects: Vec<ErrorDetail> = Vec::new();
    let Some(Value::Object(members)) = details else {
        return defects;
    };
    let name = entity_name_contract(entity_type);
    for member in ENTITY_NAME_DETAIL_MEMBERS {
        if let Some(value) = members.get(*member) {
            if !name.admits(value) {
                defects.push(invalid_detail_value(member, &name.accepts(), value));
            }
        }
    }
    let visibility = entity_visibility_contract(entity_type);
    if let Some(value) = members.get(ENTITY_VISIBILITY_DETAIL_MEMBER) {
        if !visibility.admits(value) {
            defects.push(invalid_detail_value(
                ENTITY_VISIBILITY_DETAIL_MEMBER,
                &visibility.accepts(),
                value,
            ));
        }
    }
    for (member, contract) in summary_member_contracts(entity_type) {
        if ENTITY_NAME_DETAIL_MEMBERS.contains(member) {
            continue;
        }
        if let Some(value) = members.get(*member) {
            if !contract.admits(value) {
                defects.push(invalid_detail_value(member, &contract.accepts(), value));
            }
        }
    }
    defects.extend(delivery_option_id_defects(members));
    defects
}

/// The `ErrorDetail` for a details member whose value the catalog cannot read,
/// built from the change: the member, what that member accepts, and the value
/// the change gave it.
pub(super) fn invalid_detail_value(member: &str, accepts: &str, value: &Value) -> ErrorDetail {
    ErrorDetail {
        error_code: Some(ERROR_CODE_INVALID_VALUE.to_string()),
        error_message: Some(format!(
            "Details.{member} accepts {accepts}, not {}",
            quoted(value)
        )),
    }
}
