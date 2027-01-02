// SPDX-License-Identifier: CC0-1.0

//! Amazon Kendra's published default-quota catalog.

use super::*;

/// Amazon Kendra's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `kendra` service code (what `aws
/// service-quotas list-aws-default-service-quotas --service-code kendra` reports, which is
/// the "Quotas" page of the Amazon Kendra Developer Guide), and the recorded default-quota
/// listing of that code for which `QuotaCode` publishes which quota, the name AWS words it
/// with, its limit, its `Unit`, its adjustability and the sentence published under it.
///
/// The rows this catalog publishes are the ones that evidence binds to a code: the QUERY TEXT
/// length (`L-7107C1BC`), the suggestions one query-suggestions call returns
/// (`L-4E1777B8`), the THESAURUS file size (`L-C0EA1398`, published in `Megabytes` rather
/// than as a count), the SPELL CORRECTION suggestions of a query (`L-740FA277`), the
/// additional response fields a query-suggestions call may carry (`L-31DA7514`), the
/// EXTRACTED TEXT size (`L-962D0B14`, published in `Megabytes` as well and as a HARD limit),
/// the USER GROUP list of a call's query attributes (`L-78CBE960`), the THESAURI one account
/// may hold (`L-408FF1D0`), the DEVELOPER EDITION indexes it may hold (`L-51C776DF`), the
/// COLLAPSED result items a query expands (`L-25C6FEE8`), the FEATURED documents of one
/// featured-results set (`L-2BF8365C`), the SORT configurations of a query (`L-543AB3EE`), the
/// DATA SOURCES of a developer-edition index (`L-7BC65C3F`), the FEATURED RESULTS SETS of one
/// index (`L-22D37218`), the QUERY CAPACITY units of the account (`L-332A3A1A`), the FILE SIZE
/// one ingested file may have (`L-C108EA1B`, published in `Megabytes`), the string LIST SIZE
/// one ingestion attribute may carry (`L-5D790B76`), the FAQs of the account (`L-522F5A9C`),
/// the SYNONYM RULES of one thesaurus (`L-6BFC06E7`) and the ENTERPRISE EDITION indexes an
/// account may hold (`L-4704867A`). The rest of this service's
/// published catalog names no code this catalog can cite for the quota it publishes, so it is
/// left to the default-quota-set gap rather than published under a code this catalog would be
/// guessing at — the index plane this catalog once published under a descriptive stand-in
/// among them, which that evidence reports as a surplus entry and binds to no code of its own.
pub(in crate::state) fn kendra_quotas() -> Vec<QuotaRow> {
    // The rows whose own published sentence the evidence behind this catalog leaves withheld
    // are described in the wording of their CLASS — the most of a thing one request or one
    // resource may carry — built once here with the counted phrase of the row: a choice of
    // this catalog rather than a published fact, replaced the moment the row's own sentence
    // can be sourced.
    let described = |code: &str, name: &str, counted: &str, limit: f64| {
        quota(name, limit)
            .code(code)
            .describe(&format!("{}.", maximum_number_phrase(counted)))
    };
    vec![
        quota("Characters in query text", 1000.0)
            .code("L-7107C1BC")
            .describe("The maximum number of characters in query text."),
        quota("Query suggestions returned in API", 10.0)
            .code("L-4E1777B8")
            .describe(
                "The maximum number of query suggestions returned in a GetQuerySuggestions API \
                 call.",
            ),
        // The thesaurus file: a SIZE rather than a count, so it is published in megabytes and
        // carries the sentence this service publishes a measured FILE SIZE with — `The maximum
        // <what is measured> in MB.`
        quota("Thesaurus file size", 5.0)
            .code("L-C0EA1398")
            .unit("Megabytes")
            .describe("The maximum thesaurus file size in MB."),
        // The SPELL CORRECTION suggestions of a query, whose sentence names the `Query` API
        // call the suggestions are returned in and words them as spell-CORRECTED.
        quota("Spell correction query suggestions", 1.0)
            .code("L-740FA277")
            .describe(
                "The maximum number of spell-corrected query suggestions to return in a Query \
                 API call.",
            ),
        // The additional response fields of a query-suggestions call, at the limit the
        // recorded listing states for the row, with the sentence published under that code:
        // the plane worded by the FIELDS/ATTRIBUTES to include in the response FOR query
        // suggestions, per call.
        quota("Query suggestions max additional response attributes in API", 5.0)
            .code("L-31DA7514")
            .describe(
                "The maximum number of additional fields/attributes to include in the response \
                 for query suggestions per GetQuerySuggestions API call.",
            ),
        // The EXTRACTED TEXT of a document: a size, like the thesaurus file above, so it is
        // published in megabytes, and a HARD limit of ingestion — no increase can be
        // requested for it — whose sentence names the file the text is extracted from.
        quota("Extracted text size", 5.0)
            .code("L-962D0B14")
            .unit("Megabytes")
            .fixed()
            .describe(
                "The maximum extracted text size, in MB, from a file that can be ingested.",
            ),
        // The USER GROUP list a call's query attributes may carry, at the limit and with the
        // sentence the recorded listing states for the row: the SIZE of that list per query
        // attribute, which is an allowance of the attribute rather than of the model's
        // `UserContext$Groups` bound.
        quota("Query attributes user group list size", 10.0)
            .code("L-78CBE960")
            .describe("The maximum user group list size per query attribute."),
        // The THESAURI of an INDEX, which AWS publishes as a HARD limit, and the DEVELOPER
        // EDITION indexes an account may hold, which it publishes as adjustable. The
        // thesaurus plane's sentence is the one the recorded listing states for its code,
        // counted on the index its thesauri belong to; the index plane's sentence is the one
        // the recorded listing states under its own code, which words the indexes by what the
        // account may CREATE.
        described("L-408FF1D0", "Thesauri", "thesauri per index", 1.0).fixed(),
        quota("Developer edition indexes", 10.0)
            .code("L-51C776DF")
            .describe(
                "The maximum number of developer edition indexes that can be created per \
                 account.",
            ),
        // The COLLAPSED result items a query expands: the recorded listing states its sentence
        // under the code, and that sentence is this catalog's counted-plane phrase with NO
        // closing stop, which is the form the row is built in.
        quota("Collapsed results to expand", 20.0)
            .code("L-25C6FEE8")
            .describe(&maximum_number_phrase("collapsed result items to expand")),
        // The FEATURED documents of one featured-results set, at the name and limit the
        // recorded listing states for its code; its own sentence is not among the data
        // available here, so it carries this service's counted-plane wording around the plane
        // its own name states and is replaced the moment its own sentence can be sourced (see
        // the module header).
        described(
            "L-2BF8365C",
            "Featured documents per featured results set",
            "featured documents per featured results set",
            4.0,
        ),
        // The SORT configurations of a query and the DATA SOURCES of a developer-edition index
        // (a HARD limit of that edition), each with the sentence the recorded listing states
        // under its code: the sort plane's is this service's counted-plane phrase with NO
        // closing stop, and the data-source plane's counts the sources PER developer edition
        // index and closes with one.
        quota("Sort configurations", 3.0)
            .code("L-543AB3EE")
            .describe(&maximum_number_phrase("sort configurations")),
        quota("Data sources (developer edition)", 5.0)
            .code("L-7BC65C3F")
            .fixed()
            .describe("The maximum number of data sources per developer edition index."),
        // The FEATURED RESULTS SETS of one index and the QUERY CAPACITY units of the account,
        // at the names and limits the recorded listing states for their codes. Neither row's
        // own sentence is among the data available here, so each carries this service's
        // counted-plane wording around the plane its own name states (see the module header).
        described(
            "L-22D37218",
            "Featured results sets per index",
            "featured results sets per index",
            50.0,
        ),
        // The QUERY CAPACITY units of the account, at the name, limit and sentence the
        // recorded listing states for its code: the units counted PER INDEX, which the row's
        // own name does not state.
        quota("Query capacity units", 100.0)
            .code("L-332A3A1A")
            .describe("The maximum number of query capacity units per index."),
        // The FILE SIZE one ingested file may have: a size like the thesaurus file and the
        // extracted text above, so it is published in megabytes, with the sentence the
        // recorded listing states under its code — which names the unit mid-sentence and
        // closes on what the file may be INGESTED into.
        quota("File size", 50.0)
            .code("L-C108EA1B")
            .unit("Megabytes")
            .describe("The maximum file size, in MB, that can be ingested."),
        // The string LIST SIZE one ingestion attribute may carry, counted rather than measured,
        // with the sentence the recorded listing states under its code: the list size counted
        // PER ingestion attribute, the form this service words its user-group list plane above
        // with, around this row's own plane.
        quota("Ingestion attributes string list size", 10.0)
            .code("L-5D790B76")
            .describe("The maximum string list size per ingestion attribute."),
        // The FAQs and the SYNONYM RULES of a thesaurus, and the ENTERPRISE EDITION indexes an
        // account may hold: three more rows of this catalog, each published under the code,
        // with the name and at the limit a source available here states for it. None of their
        // own sentences is among that data, so the FAQ and synonym planes carry this service's
        // counted-plane wording around the plane each name states and the enterprise-index row
        // carries the form this service words its SOURCED index plane with (`L-51C776DF`, the
        // developer edition indexes an account may create), each replaced the moment its own
        // sentence can be sourced (see the module header).
        described("L-522F5A9C", "FAQs", "FAQs", 30.0),
        described(
            "L-6BFC06E7",
            "Synonym rules per thesaurus",
            "synonym rules per thesaurus",
            10_000.0,
        ),
        quota("Enterprise edition indexes", 10.0)
            .code("L-4704867A")
            .describe(
                "The maximum number of enterprise edition indexes that can be created per \
                 account.",
            ),
    ]
}
