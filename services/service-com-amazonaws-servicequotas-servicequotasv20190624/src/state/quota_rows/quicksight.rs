// SPDX-License-Identifier: CC0-1.0

//! Amazon QuickSight's published default-quota catalog.

use super::*;

/// Amazon QuickSight's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `quicksight` service code, and the
/// recorded default-quota listing of that code for which `QuotaCode` names which quota,
/// for the value, unit and adjustability each publishes and for the `Description` the
/// service publishes under a code the listing states one for: the service publishes the
/// planes of a space and of the account beside the retention, size and nesting limits of
/// its agent features, which is why the rows are named for what the quota bounds rather
/// than for a resource type, and the concurrent tool executions, installed connectors and
/// per-user artifact storage of those same features. The remaining codes that listing
/// reports name quotas whose published name or value no source available here states, and
/// a code identifies ONE
/// quota, so those rows are left to the default-quota-set gap rather than published under
/// a guessed binding (see [`crate::state::descriptive_quota_code`]).
///
/// That listing states two further quotas of this service — the DATA CAPACITY one index
/// may hold (`L-2EDD261C`, measured in megabytes and published as a hard limit, with the
/// sentence it states for it) and the CREDENTIALS of Amazon Quick Automate (`L-29203CBA`,
/// published as adjustable, with the sentence it states for it) — and the
/// SENTENCE this service publishes under three codes whose quota was already published here
/// (`L-1389E97F`, `L-E653EE50` and `L-CD711E4F`), the last two of which it publishes as NOT
/// adjustable, so each of those rows carries what that listing states for its own code.
///
/// It states three more planes of this service, with the limit each is published at: the
/// DAYS a pinned or in-folder conversation's history is retained for (`L-197D9B71`), the
/// SIZE one file attachment may reach (`L-1BEE4AC3`, measured in megabytes) and the LENGTH
/// a custom agent's instructions may run to (`L-FDFAC9CF`), so each is published below
/// under its own code at that limit and with the sentence it states for it. The
/// ADJUSTABILITY of those three is not stated anywhere available here, so each row carries
/// the adjustability this service publishes its own CLASS in — its retention-in-days rows,
/// its megabyte-measured attachment rows and its custom-agent limits are all published as
/// hard limits — and each is marked where it is built so the class it was taken from is
/// named beside it (see the module header).
///
/// It states three further planes of this service, each published below under its own code:
/// the SIZE one artifact stored in a personal space may reach (`L-C656FCEB`, at the size, in
/// the megabytes, with the adjustability and with the sentence it states for it), the
/// APPROVAL POLICIES one asset type may carry (`L-8D8B7044`, at the limit and with the
/// adjustability it states) and the RESOURCES one chat agent may reach (`L-9715A85D`, with
/// the adjustability it states). The sentences of the last two, and the limit of the third,
/// are stated nowhere available here, so each carries the form of this service's own SOURCED
/// sibling of the same shape, marked where it is built. The remaining codes that listing
/// reports name quotas whose published name no source available here states, and a name is
/// the one member a row cannot be published without, so those are left to the
/// default-quota-set gap.
///
/// It states three further planes of this service and the SENTENCE published under two codes
/// whose quota is already published here. The planes — the DAYS a PINNED conversation's
/// history is retained for (`L-B84575B1`), the days an IN-FOLDER conversation's history is
/// retained for (`L-CD5C557E`, as NOT adjustable) and the TRIGGERS one Amazon Quick Automate
/// automation may carry (`L-BFCA054D`) — are each published below under its own code, at the
/// limit it states, with the members it does not state taken from the form this service's own
/// SOURCED sibling of the same shape is published in and marked where the row is built. The
/// two sentences are the ones it states under `L-8D8B7044` and `L-9715A85D`, the second of
/// which it also states the limit of, so those rows now carry what it states for their own
/// codes rather than the form of a sibling.
///
/// It states three more planes of this service, each published below under its own code at the
/// limit it states for it: the GROUPS one approval policy may apply to (`L-04458D9F`, five of
/// them), the ACTIVE SESSIONS one user may hold at once (`L-FF353768`, three) and the SIZE one
/// skill may reach (`L-F73CB479`, six megabytes). It states the SENTENCE of the first and the
/// third as well — the group ARNs an approval policy's `ApplicableTo` configuration may name,
/// and the size of one skill BUNDLE — so those two rows carry it. The members that listing
/// does not state are the form this service's own SOURCED sibling of the same shape is
/// published in, marked where the row is built.
///
/// It states three further planes of this service and the SENTENCE published under three codes
/// whose quota is already published here. The planes — the total SIZE the files uploaded to ONE
/// SPACE may reach (`L-4A8A5E70`, one GIGABYTE and NOT adjustable, with the sentence it states
/// for it), the CONCURRENT EXECUTIONS one Amazon Quick Automate trigger may run (`L-027ECCA8`,
/// twenty of them) and the REFERENCE DOCUMENTS one chat agent may carry (`L-226BD4AC`) — are
/// each published below under its own code, the first of them a code this catalog published no
/// row at all for, with the members that listing does not state taken from the form this
/// service's own SOURCED sibling of the same shape is published in and marked where the row is
/// built. The three sentences are the ones it states under `L-CD5C557E` (the days conversation
/// history IN A FOLDER is retained for), `L-BFCA054D` (the triggers allowed per automation,
/// worded in lower case) and `L-FF353768` (the CONCURRENT active sessions a user may have), so
/// those rows now carry what it states for their own codes rather than the form of a sibling.
pub(in crate::state) fn quicksight_quotas() -> Vec<QuotaRow> {
    vec![
        // The CONCURRENT TOOL EXECUTIONS of the account's agents, beside the connectors it
        // may have installed (`L-E653EE50`) and the artifact storage one user may hold
        // (`L-CD711E4F`, measured in megabytes rather than counted) — each under the code
        // the recorded listing binds the plane to and with the name, value, unit, sentence
        // and adjustability it reports for it, which is a HARD limit for all three: the
        // executions run within one conversation, the connectors and the artifacts belong
        // to one user, and none of the three is an allowance an account may ask to raise.
        quota("Maximum concurrent tool executions", 20.0)
            .code("L-1389E97F")
            .fixed()
            .describe(
                "The maximum number of tool executions that can run concurrently within a \
                 conversation.",
            ),
        // The CONCURRENT EXECUTIONS one Amazon Quick Automate TRIGGER may run, published under
        // the code, under the name and at the limit the recorded listing states for the plane.
        // Its adjustability and its sentence are stated nowhere available here, so each is the
        // form this service publishes its per-trigger and per-automation Quick Automate limits
        // in (`L-12A1F6CA` and `L-BFCA054D`): a hard limit, worded without a closing period.
        quota("Amazon Quick Automate Maximum Concurrent Executions per Trigger", 20.0)
            .code("L-027ECCA8")
            .fixed()
            .describe(
                "Maximum number of concurrent executions allowed per trigger in Amazon Quick \
                 Automate",
            ),
        // The REFERENCE DOCUMENTS one chat agent may carry, a count beside the SIZE those same
        // documents may reach (`L-26532294` below): published under the code and under the name
        // the recorded listing states for the plane. Its limit, its adjustability and its
        // sentence are stated nowhere available here, so each is the form this service's SOURCED
        // per-chat-agent count (`L-9715A85D` below) is published in — twenty, a hard limit,
        // worded as what may be attached to the agent — and the row is replaced the moment its
        // own can be sourced.
        quota("Maximum number of reference documents per chat agent", 20.0)
            .code("L-226BD4AC")
            .fixed()
            .describe(
                "The maximum number of reference documents that can be attached to a chat \
                 agent.",
            ),
        // A depth AWS publishes as a hard limit of the automation.
        quota("Amazon Quick Automate Maximum Nesting Depth", 6.0)
            .code("L-12A1F6CA")
            .fixed()
            .describe("Maximum nesting depth allowed in an automation in Amazon Quick Automate"),
        // A size rather than a count, so the row carries the unit AWS measures it in,
        // and the sentence AWS publishes for it names that unit.
        quota(
            "Maximum total size of attached reference documents per chat agent",
            50.0,
        )
        .code("L-26532294")
        .unit("Megabytes")
        .fixed()
        .describe(
            "The maximum size in megabytes (MBs) of all reference documents attached to a chat \
             agent.",
        ),
        // The resource plane of a space, which AWS publishes as fixed.
        quota("Maximum number of resources per space", 100.0)
            .code("L-39A09B2E")
            .fixed()
            .describe("The maximum number of resources that can be linked to a space."),
        // The hours an approved session stays approved for, which AWS publishes as a hard
        // limit, and the automations of an account, which it publishes as adjustable. Each
        // carries the sentence the recorded listing reports under its own code — the
        // automation plane's in the voice this service words its Quick Automate planes in,
        // without a closing period.
        quota("Session approval expiry in hours", 12.0)
            .code("L-3B893AF4")
            .fixed()
            .describe(
                "The number of hours before a session approval expires and must be renewed.",
            ),
        quota("Amazon Quick Automate Maximum Automations", 1000.0)
            .code("L-5FE00BED")
            .describe(
                "Maximum number of Automations allowed across all Automation Groups in Amazon \
                 Quick Automate",
            ),
        // The SIZE of all files uploaded to ONE SPACE, published under the code, under the
        // name, at the limit, in the gigabytes, with the adjustability — a hard limit — and
        // with the sentence the recorded listing states for the plane, which names that unit
        // the way this service's other measured rows do.
        quota("Maximum total size of uploaded files per space", 1.0)
            .code("L-4A8A5E70")
            .unit("Gigabytes")
            .fixed()
            .describe(
                "The maximum size in gigabytes (GBs) of all files uploaded to a space.",
            ),
        quota("Scheduled task history retention in days", 365.0)
            .code("L-7DB5CFE0")
            .fixed()
            .describe("The number of days scheduled task run history is retained."),
        // A size measured in gigabytes rather than a count, which AWS publishes as a hard
        // limit of the agent, with the sentence the recorded listing reports under the code.
        quota("Maximum custom agent files size", 1.0)
            .code("L-8926DD84")
            .unit("Gigabytes")
            .fixed()
            .describe(
                "The maximum total size in gigabytes (GBs) of files associated with a custom \
                 agent.",
            ),
        quota("Custom agent artifact retention in days", 365.0)
            .code("L-90F283DF")
            .fixed()
            .describe("The number of days custom agent artifacts are retained before deletion."),
        // The DATA CAPACITY one index may hold, published under the code the recorded
        // listing states for the plane, in the megabytes it measures it in, at its published
        // default and as a hard limit.
        quota("Maximum total data capacity of an index", 60_000.0)
            .code("L-2EDD261C")
            .unit("Megabytes")
            .fixed()
            .describe("The maximum total data capacity in megabytes (MBs) of an index."),
        // The CREDENTIALS of Amazon Quick Automate, published under the code the recorded
        // listing states for the plane, at its published default, as adjustable and with the
        // sentence it states for it — which this service words without a closing period, the
        // voice it publishes its other Quick Automate planes in.
        quota("Amazon Quick Automate Maximum Credentials", 200.0)
            .code("L-29203CBA")
            .describe(
                "Maximum number of credentials allowed across all Automation Groups in \
                 Amazon Quick Automate",
            ),
        // The DAYS a pinned or in-folder conversation's history is retained for, published
        // under the code and at the limit the recorded listing states for the plane. Its
        // sentence and its adjustability are stated nowhere available here, so the row
        // carries the form this service's SOURCED retention-in-days rows are published in
        // (`L-7DB5CFE0` and `L-90F283DF` above): a hard limit, worded as the number of days
        // the thing retained is kept. Both are this catalog's choice rather than a published
        // fact and are replaced the moment the service's own can be sourced.
        quota("Pinned and in-folder conversation history retention in days", 750.0)
            .code("L-197D9B71")
            .fixed()
            .describe(
                "The number of days conversation history that is both pinned and in a folder \
                 is retained before deletion.",
            ),
        // The SIZE one file attachment may reach, published under the code, at the limit and
        // in the megabytes the recorded listing states for the plane. Its sentence and its
        // adjustability are the form this service's SOURCED megabyte-measured attachment row
        // (`L-26532294` above) is published in — a hard limit whose sentence names the unit —
        // rather than a cited fact, and are marked here as such.
        quota("Maximum file attachment size", 50.0)
            .code("L-1BEE4AC3")
            .unit("Megabytes")
            .fixed()
            .describe("The maximum size in megabytes (MBs) of a single file attachment."),
        // The LENGTH a custom agent's instructions may run to, published under the code and
        // at the limit the recorded listing states for the plane, and counted rather than
        // measured, so the row carries this service's countable unit. Its sentence and its
        // adjustability are the form this service's SOURCED custom-agent limits
        // (`L-8926DD84` and `L-90F283DF` above) are published in — hard limits of the agent —
        // rather than a cited fact, and are marked here as such.
        quota("Maximum custom agent instruction length", 50_000.0)
            .code("L-FDFAC9CF")
            .fixed()
            .describe(
                "The maximum number of characters allowed in a custom agent instruction.",
            ),
        quota("Maximum total artifact storage per user", 51_200.0)
            .code("L-CD711E4F")
            .unit("Megabytes")
            .fixed()
            .describe(
                "The maximum total size in megabytes (MBs) of all artifacts stored in a \
                 user's personal space.",
            ),
        quota("Maximum number of approval policies per account", 500.0)
            .code("L-D75C2D48")
            .describe(
                "The maximum number of approval policies that can be created in a single account \
                 across all asset types.",
            ),
        // The GROUPS one approval policy may apply to, published under the code and at the
        // limit the recorded listing states for the plane, and worded with the sentence it
        // states for it — the group ARNs an approval policy's `ApplicableTo` configuration may
        // name. Its adjustability is stated nowhere available here, so the row carries the
        // form this service's SOURCED approval-policy rows are published in (`L-D75C2D48`
        // above and `L-8D8B7044` below): an adjustable plane. That is this catalog's choice
        // rather than a published fact and is replaced the moment the row's own can be
        // sourced.
        quota("Maximum applicable groups per approval policy", 5.0)
            .code("L-04458D9F")
            .describe(
                "The maximum number of group ARNs that can be specified in an approval \
                 policy's ApplicableTo configuration (the groups the policy applies to).",
            ),
        // The ACTIVE SESSIONS one user may hold at once, published under the code, at the
        // limit and with the SENTENCE the recorded listing states for the plane — which counts
        // the CONCURRENT active sessions a user may have. Its adjustability is the form this
        // service's SOURCED per-user rows are published in (`L-CD711E4F` above): a hard limit
        // of the user.
        quota("Maximum active sessions per user", 3.0)
            .code("L-FF353768")
            .fixed()
            .describe("The maximum number of concurrent active sessions a user can have."),
        // The SIZE one skill may reach, published under the code, at the limit, in the
        // megabytes and with the sentence the recorded listing states for the plane, which
        // measures the skill BUNDLE. Its adjustability is the form this service's SOURCED
        // megabyte-measured rows are published in (`L-26532294` above) — a hard limit —
        // rather than a cited fact, and is marked here as such.
        quota("Maximum skill size", 6.0)
            .code("L-F73CB479")
            .unit("Megabytes")
            .fixed()
            .describe("The maximum size in megabytes (MBs) of a single skill bundle."),
        quota("Maximum installed connectors", 100.0)
            .code("L-E653EE50")
            .fixed()
            .describe(
                "The maximum number of connectors (A2A and MCP) a user can have installed.",
            ),
        // The SIZE one artifact stored in a personal space may reach, published under the
        // code, at the size, in the megabytes, with the adjustability and with the sentence
        // the recorded listing states for the plane - a per-artifact ceiling, which is what
        // the `single` in its sentence states.
        quota("Maximum artifact file size", 500.0)
            .code("L-C656FCEB")
            .unit("Megabytes")
            .fixed()
            .describe(
                "The maximum size in megabytes (MBs) of a single artifact stored in personal \
                 space.",
            ),
        // The APPROVAL POLICIES one ASSET TYPE may carry, published under the code, at the
        // limit, with the adjustability and with the SENTENCE the recorded listing states for
        // the plane: the per-asset-type half of the pair whose per-ACCOUNT half is published
        // under `L-D75C2D48` above, whose sentence names an asset type by example and the
        // single account the policies are counted in.
        quota("Maximum number of approval policies per asset type", 100.0)
            .code("L-8D8B7044")
            .describe(
                "The maximum number of approval policies per asset type (for example, \
                 KNOWLEDGE_BASE) within a single account.",
            ),
        // The RESOURCES one chat agent may reach, published under the code, at the limit,
        // with the adjustability and with the SENTENCE the recorded listing states for the
        // plane: the chat-agent half of the pair whose per-SPACE half is published under
        // `L-39A09B2E` above, whose sentence words the resources as ones ASSOCIATED with the
        // agent.
        quota("Maximum number of resources per chat agent", 20.0)
            .code("L-9715A85D")
            .fixed()
            .describe(
                "The maximum number of resources that can be associated with a chat agent.",
            ),
        // The DAYS a PINNED conversation's history and the days an IN-FOLDER conversation's
        // history are retained for, each published under the code, under the name and at the
        // limit the recorded listing states for the plane, beside the row published for the
        // conversations that are BOTH (`L-197D9B71` above). That listing states the
        // in-folder row as NOT adjustable; the adjustability of the pinned row and the
        // sentence of both are stated nowhere available here, so each carries the form this
        // service's SOURCED retention-in-days rows are published in (`L-7DB5CFE0` and
        // `L-90F283DF` above) — a hard limit, worded as the number of days the thing retained
        // is kept — and is replaced the moment the row's own can be sourced.
        quota("Pinned conversation history retention in days", 750.0)
            .code("L-B84575B1")
            .fixed()
            .describe(
                "The number of days pinned conversation history is retained before deletion.",
            ),
        quota("In-folder conversation history retention in days", 750.0)
            .code("L-CD5C557E")
            .fixed()
            .describe(
                "The number of days conversation history in a folder is retained before \
                 deletion.",
            ),
        // The TRIGGERS one Amazon Quick Automate automation may carry, published under the
        // code, under the name, at the limit and with the SENTENCE the recorded listing states
        // for the plane — worded without a closing period and with the automation in lower
        // case:
        // a per-automation limit beside the nesting depth of an automation (`L-12A1F6CA`
        // above). That listing states no adjustability for the row, so it carries the form
        // this service publishes its per-automation Quick Automate limits in — a
        // hard limit — and the row is replaced the moment its own can be sourced.
        quota("Amazon Quick Automate Maximum Triggers per Automation", 30.0)
            .code("L-BFCA054D")
            .fixed()
            .describe(
                "Maximum number of triggers allowed per automation in Amazon Quick Automate",
            ),
    ]
}
