Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: controlcatalog.list-objectives-filter-by-domain-matches
Issue-Shape-Id: com.amazonaws.controlcatalog#ControlCatalog
Issue-Key: controlcatalog.list-objectives-filter-by-domain-matches|run#8|AssertionError|assert len(objectives) > 0, f"domain {domain['Arn']} has no objectives"
Issue-Finder-Service: com.amazonaws.controlcatalog#ControlCatalog
Issue-Trace-Services: com.amazonaws.controlcatalog#ControlCatalog
Issue-Commit: e5163d495ad70a292a7d73422a4de199b6f5cacb

# controlcatalog ListObjectives returns an empty Objectives list for a domain ListDomains publishes, dead-ending the domain -> objective walk

> _Note: this issue was identified against the code base at commit `e5163d495ad70a292a7d73422a4de199b6f5cacb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListObjectives

## Description
This issue carries 1 cause, on service controlcatalog.

Cause 1 of 1: ListObjectives narrowed by a domain ARN taken straight from ListDomains answers HTTP 200 with an empty Objectives list, because the seeded ontology serves domains whose entire objective set it does not serve.
  Failing check ids: controlcatalog.list-objectives-filter-by-domain-matches.
  AWS: Smithy (services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json): ListObjectives -> POST /objectives, http code 200, output ListObjectivesResponse.Objectives (target ObjectiveSummaryList) @required plus optional NextToken; input ObjectiveFilter documented as "An optional filter that narrows the results to a specific domain. This filter allows you to specify one domain ARN at a time", and the operation doc: "Returns a paginated list of objectives from the Control Catalog. You can apply an optional filter to see the objectives that belong to a specific domain. If you don't provide a filter, the operation returns all objectives." ListDomains -> POST /domains returns the published domain set (Domains @required). The Control Catalog is a publication whose ontology is domain -> objective -> common control: every domain AWS publishes carries published objectives, so a domain ARN harvested from ListDomains, fed back as ObjectiveFilter.Domains[0].Arn, answers 200 with a non-empty Objectives list whose every member's Domain.Arn is that domain. Recorded behavior confirms this for the domain at issue: the Legal domain arn:aws:controlcatalog:::domain/1yz9ep0ymkt1vufn0y3kyyhzv publishes objective arn:aws:controlcatalog:::objective/b6m4bg3ob2ykcngfb5w31or7t "Privacy Laws" (quoted from the recording cited in open issue 20270102T050447Z).
  Emulator: ListDomains(MaxResults=1) serves that Legal domain, and ListObjectives(ObjectiveFilter={Domains:[{Arn: <that domain ARN>}]}, MaxResults=100) answers HTTP 200 with Objectives = [] — no error, no NextToken, just an empty @required list. The filter machinery itself is sound (src/ops/list_objectives.rs lines 210-243 reads the single-ARN filter through crate::state::SingleResourceFilter and narrows with admits(), src/state.rs lines 729-772); the catalog behind it is the cause. src/state/published_ontology.rs serves a DOMAIN only if PUBLISHED_CATALOG_IDENTIFIERS records the catalog's own opaque identifier for it, and every domain in the table has one (every_domain_has_a_published_identifier, lines 2615-2627), while an OBJECTIVE is served only if its own identifier is recorded there too — and the identifier table (lines 1907-2064) records identifiers for 13 domains and only a subset of objectives, with not one objective under the "legal" domain slug (DOMAIN, "legal", "1yz9ep0ymkt1vufn0y3kyyhzv" at line 1931). The module's own doc states the consequence at lines 75-82: "a domain whose objectives are all in one of them answers a listing narrowed to it with no objectives". The domain is therefore published to clients while everything beneath it is withheld.
  Why: a client walks the catalog top-down — ListDomains, then ListObjectives per domain ARN, then ListCommonControls per objective ARN. For such a domain the walk dead-ends at step two: the client sees a domain with zero objectives and zero common controls, so compliance tooling reports the domain as having no coverage, a UI renders an empty branch, and the objectives AWS does publish under it (and the common controls under those) are unreachable by any call. Because Objectives is @required, a generated SDK client accepts the empty list as a legitimate "no matches" answer rather than an error, so the gap is silent.
  Fix: the seeded ontology — src/state/published_ontology.rs — must carry, for every domain it serves, the objectives AWS publishes under that domain together with the catalog's published opaque identifiers in PUBLISHED_CATALOG_IDENTIFIERS (and their published Name/Description), so that no served domain has an empty objective set; alternatively the seed must not serve a domain whose objectives it cannot serve. No change is needed in src/ops/list_objectives.rs or in crate::state::SingleResourceFilter.
  Traces: behavioral check controlcatalog.list-objectives-filter-by-domain-matches.

Related open issue, which does NOT cover this cause: 20270102T050447Z-controlcatalog-listcontrols-and-listobjectives-serve-an-incomplete-control-catalog.md reports the UNFILTERED ListObjectives page omitting 30 recorded objectives, keyed to the wire fixture controlcatalog-catalog-list-objectives#task#1 and to per-ARN replay keys; it carries no behavioral replay key and says nothing about a served domain whose filtered objective list comes back empty, so closing it against that fixture's 30 ARNs would not guarantee that every domain ListDomains serves has objectives.

## Evidence
Behavioral check controlcatalog.list-objectives-filter-by-domain-matches (group filtering), verdict [mismatch]:

  AssertionError: domain arn:aws:controlcatalog:::domain/1yz9ep0ymkt1vufn0y3kyyhzv has no objectives
  at check_controlcatalog_list_objectives_filter_by_domain_matches.py:24, on `assert len(objectives) > 0`.

What the check did, in order:
  1. ListDomains(MaxResults=1) -> HTTP 200; Domains[0].Arn = arn:aws:controlcatalog:::domain/1yz9ep0ymkt1vufn0y3kyyhzv (the published Legal domain; that ARN sorts first in the emulator's ARN-keyed domain map, so it is the one any client that takes the first domain gets).
  2. ListObjectives(MaxResults=100) -> HTTP 200 with a non-empty Objectives list (so the catalog does serve objectives, for other domains).
  3. ListObjectives(ObjectiveFilter={"Domains":[{"Arn":"arn:aws:controlcatalog:::domain/1yz9ep0ymkt1vufn0y3kyyhzv"}]}, MaxResults=100) -> HTTP 200 with Objectives = [].

Expected (AWS): HTTP 200 with at least one ObjectiveSummary, every member carrying Domain.Arn equal to the filtered domain ARN — for this domain, AWS publishes objective/b6m4bg3ob2ykcngfb5w31or7t "Privacy Laws" among others (that ARN and name are that recording's values filling the template; the requirement is that a published domain's objective set is non-empty and that the filter returns it, not these particular ids).
Actual (emulator): HTTP 200 with an empty Objectives list. No error code and no message are involved — the status is the success status and the divergence is the contents of the @required list.

Not an environment artifact: the domain and objective ARNs are global, published, account-independent catalog identifiers; no host, port, request id, generated id or clock value takes part.

Corroborating code in the checkout (citations, not a patch):
  services/service-com-amazonaws-controlcatalog-controlcatalog/src/state/published_ontology.rs:1931 — (DOMAIN, "legal", "1yz9ep0ymkt1vufn0y3kyyhzv") is recorded, so the Legal domain IS served.
  .../src/state/published_ontology.rs:1907-2064 — PUBLISHED_CATALOG_IDENTIFIERS records an OBJECTIVE identifier for objectives of the asset-management, data-protection, identity-and-access-management, incident-management and business-continuity domains only; none for any objective of "legal".
  .../src/state/published_ontology.rs:75-82 — module doc: an entry whose published identifier/wording is not held "is not served either ... and a domain whose objectives are all in one of them answers a listing narrowed to it with no objectives".
  .../src/ops/list_objectives.rs:210-243 and .../src/state.rs:729-772 — the ObjectiveFilter path resolves the domain ARN and narrows correctly; it is the absent objective records, not the filter, that empty the page.

## Steps to Reproduce
Prerequisite: the emulator is built and serving, and controlcatalog is bootstrapped.

1. Replay behavioral check controlcatalog.list-objectives-filter-by-domain-matches.
2. Equivalently, by hand against the emulator's controlcatalog endpoint:
   a. POST /domains with {"MaxResults": 1} and take Domains[0].Arn (the emulator returns arn:aws:controlcatalog:::domain/1yz9ep0ymkt1vufn0y3kyyhzv, the published Legal domain).
   b. POST /objectives with {"MaxResults": 100} — note the unfiltered page is non-empty.
   c. POST /objectives with {"ObjectiveFilter": {"Domains": [{"Arn": "<the ARN from (a)>"}]}, "MaxResults": 100}.
3. Observe HTTP 200 with Objectives = [], where AWS returns that domain's published objectives (e.g. objective/b6m4bg3ob2ykcngfb5w31or7t "Privacy Laws").
4. Generalise the check: for every Arn in the full ListDomains page, the filtered ListObjectives page must be non-empty; today several published domains answer empty.

After a fix, re-replay controlcatalog.list-objectives-filter-by-domain-matches; it must pass before the issue is submitted.
