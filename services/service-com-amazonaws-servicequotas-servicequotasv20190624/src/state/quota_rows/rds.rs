// SPDX-License-Identifier: CC0-1.0

//! Amazon RDS's published default-quota catalog.

use super::*;

/// The `AWS/Usage` display name Amazon RDS publishes its usage counts under, which is
/// the `Service` dimension of every metered RDS quota.
const RDS_USAGE_SERVICE: &str = "RDS";

/// One Amazon RDS RESOURCE plane as RDS publishes it: a count of the resources of one
/// plane, metered by that plane's `AWS/Usage` `ResourceCount` series over the ONE-HOUR
/// window this service publishes its resource counts over.
///
/// SOURCE: the recorded default-quota listing of `rds`, whose metered rows all carry
/// that window and a `ResourceCount` metric whose `Resource` dimension is the series
/// the plane's count is published under. Every member of such a row but the plane's own
/// name, series and limit is the same across the class, so one constructor fills it and
/// two metered planes cannot drift apart.
fn rds_resource_plane(code: &str, quota_name: &str, value: f64, resource: &str) -> QuotaRow {
    quota(quota_name, value)
        .code(code)
        .period(1, "HOUR")
        .metric(usage_metric(
            RDS_USAGE_SERVICE,
            &[
                ("Class", "None"),
                ("Resource", resource),
                ("Type", "Resource"),
            ],
        ))
}

/// Amazon RDS's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `rds` service code (the
/// "Quotas and constraints for Amazon RDS" page of the Amazon RDS User Guide), and
/// the recorded default-quota listing of that code for which `QuotaCode` names which
/// quota, for the sentence published under each, for the ONE-HOUR window RDS publishes
/// its resource planes over and for the `AWS/Usage` `ResourceCount` metric it meters
/// them with. The rest of the service's published catalog names no quota this catalog
/// can cite under the remaining codes that listing reports, so those rows are left to
/// the default-quota-set gap rather than published under a guessed binding (see
/// [`super::descriptive_quota_code`]).
///
/// That listing does state eight further quotas of this service: the PROXY plane of the
/// account (`L-D94C7EA3`, metered like every other resource plane here, under its own
/// `Proxies` series), the IAM-ROLE plane of one DB cluster (`L-E094F43D`, under its
/// `DBClusterRoles` series and with the sentence it states for it), the DB SUBNET GROUP plane
/// of the account (`L-48C6BF61`), the DB INSTANCE plane of the account (`L-7B6409FD`, over
/// the same one-hour window), its MANUAL DB CLUSTER SNAPSHOTS (`L-9B510759`, under its own
/// `ManualClusterSnapshots` series), its EVENT SUBSCRIPTIONS (`L-A59F4C87`) and two
/// more Data API planes — the requests against one secret that may be processed at the same
/// time (`L-E79969BF`) and the size a Data API result set may reach
/// (`L-BDB2F348`) — so those are published here under those codes, each with the sentence
/// that listing states for it.
///
/// It states three further resource planes of this service, each published below under the
/// code it names and metered the way every resource plane here is: the MANUAL DB INSTANCE
/// SNAPSHOTS of the account (`L-272F1212`, at the limit, under its own `ManualSnapshots`
/// series and with the sentence it states for it), its OPTION GROUPS (`L-9FA33840`, under
/// its `OptionGroups` series) and its INTEGRATIONS (`L-CB9BE6F8`, at the limit, under its
/// `Integrations` series and as NOT adjustable). The sentences of the last two, and the
/// limit of the second, are stated nowhere available here, so each carries the form this
/// service publishes the class in.
///
/// It states three further planes of this service and the SENTENCE published under
/// `L-CB9BE6F8`, which words the integrations as ones ALLOWED in this account in the current
/// AWS Region the way the rest of this service's sourced per-account planes are worded. The
/// planes are the IAM-ROLE plane of ONE DB INSTANCE (`L-DD2301CA`, at the limit, under its
/// `DBInstanceRoles` series and with the sentence of its per-CLUSTER sibling), the DB CLUSTER
/// PARAMETER GROUPS of the account (`L-E4C808A8`, at the limit it states) and the per-second
/// REQUEST plane of the Aurora Serverless v1 Data API (`L-ECDFB241`, over the one-second
/// window it states and as not adjustable), each published below under its own code with the
/// members that listing does not state taken from the form this service publishes the class
/// in and marked where the row is built.
///
/// For that Data API rate row it states three more members, all published below: the `Data
/// API requests per second` name it publishes the plane under, and the `AWS/Usage` `CallCount`
/// series it is metered by, whose `Service` dimension is the Data API's own display name
/// ([`RDS_DATA_API_USAGE_SERVICE`]) rather than this service's. It states two further planes
/// too — the DB SHARD GROUPS of the account (`L-75AC651F`, at the limit, over the
/// five-minute window, under the `ResourceCount` series of the shard-group resource and with
/// the sentence it states) and the SIZE one Data API JSON response string may reach
/// (`L-C0506D15`, at the limit, in the megabytes and with the sentence it states) — so each
/// is published below under its own code, beside two more it binds: the DB CLUSTER plane of
/// the account (`L-952B80B8`, at the limit, over the one-hour window, under its own
/// `DBClusters` series and with the sentence it states for the code) and the AUTHORIZATIONS of
/// one DB SECURITY GROUP (`L-AA8B1026`, with the sentence it states for the code).
///
/// It states two further resource planes of this service, each published below under the code
/// it names and metered the way every resource plane here is: the CUSTOM ENGINE VERSIONS of
/// the account (`L-A399AC0B`, at the limit, under its own `CustomEngineVersions` series) and
/// the storage ALL the account's DB instances may take together (`L-7ADDB58A`, at the limit,
/// under its `AllocatedStorage` series). It binds one more code to a resource plane of this
/// service whose own quota it does not name (`L-732153D0`), published below under the plane
/// the catalog's sourced rows leave unpublished and marked where it is built.
pub(in crate::state) fn rds_quotas() -> Vec<QuotaRow> {
    vec![
        // The read-replica plane of ONE primary DB instance, metered like the rows
        // below. The series RDS publishes the count under names the plane the quota
        // counts (`ReadReplicasPerMaster`), and the sentence is the recorded listing's,
        // which states BOTH facts of the plane: the count, and that the limit is not
        // adjustable for Aurora however adjustable the quota itself is.
        rds_resource_plane(
            "L-5BC124EF",
            "Read replicas per primary",
            15.0,
            "ReadReplicasPerMaster",
        )
        .describe(
            "The maximum number of read replicas per primary DB instance. This quota can't \
             be adjusted for Amazon Aurora.",
        ),
        // The RESERVED-instance plane of the account, metered like the planes beside it:
        // its purchased reservations are counted for the account in ONE Region, which is
        // what the sentence the recorded listing publishes for it states. The series the
        // count is published under is the plane's own name, the form this service's
        // metered rows name theirs in, rather than a cited fact.
        rds_resource_plane(
            "L-78E853F4",
            "Reserved DB instances",
            40.0,
            "ReservedDbInstances",
        )
        .describe(
            "The maximum number of reserved DB instances allowed in this account in the \
             current AWS Region",
        ),
        // A per-cluster plane RDS meters: the `Service` dimension and the `Resource`
        // series the count is published under are the ones the recorded row carries,
        // and the sentence names the Region the cluster's endpoints are counted in
        // and what a reading of the plane means.
        rds_resource_plane(
            "L-9372BAB3",
            "Custom endpoints per DB cluster",
            5.0,
            "CustomEndpointsPerDBCluster",
        )
        .describe(
            "The maximum number of custom endpoints that you can create per Aurora DB \
             cluster in this account in the current Region. This value reflects the \
             highest number of custom endpoints in a DB cluster in the account. Other DB \
             clusters in the account might have a lower number of custom endpoints.",
        ),
        // The subnet plane of ONE DB subnet group, metered like the planes beside it and
        // published as NOT adjustable: a subnet group's size is a property of the service
        // rather than an allowance an account may ask to have raised. The series the
        // count is published under names the plane the quota counts, as every metered row
        // of this service does.
        rds_resource_plane(
            "L-6F3ACC36",
            "Subnets per DB subnet group",
            20.0,
            "SubnetsPerDBSubnetGroup",
        )
        .fixed()
        .describe("The maximum number of subnets per DB subnet group"),
        // The PROXY plane of the account, published under the code the recorded listing
        // states for it and metered the way every resource plane of this service is: the
        // plane's own `Proxies` series, over the one-hour window.
        rds_resource_plane("L-D94C7EA3", "Proxies", 20.0, "Proxies").describe(
            "The maximum number of proxies allowed in this account in the current AWS Region",
        ),
        // The IAM-ROLE plane of ONE DB cluster, published under the code, at the limit,
        // over the window, under the `ResourceCount` series and with the sentence the
        // recorded listing states for it: the roles a single Aurora DB cluster may have
        // associated with it.
        rds_resource_plane(
            "L-E094F43D",
            "IAM roles per DB cluster",
            5.0,
            "DBClusterRoles",
        )
        .describe("The maximum number of IAM roles associated with a DB cluster"),
        // The DB INSTANCE plane of the account and its MANUAL DB CLUSTER SNAPSHOTS, each
        // published under the code, at the limit, over the one-hour window, under the
        // `ResourceCount` series and with the sentence the recorded listing states for it:
        // the instances of the account's Region, and the snapshots it has taken by hand.
        rds_resource_plane("L-7B6409FD", "DB instances", 40.0, "DBInstances").describe(
            "The maximum number of DB instances allowed in this account in the current Region",
        ),
        rds_resource_plane(
            "L-9B510759",
            "Manual DB cluster snapshots",
            100.0,
            "ManualClusterSnapshots",
        )
        .describe("The maximum number of manual DB cluster snapshots"),
        // The EVENT-SUBSCRIPTION plane of the account, published under the code, at the limit
        // and with the sentence the recorded listing states for it, and over no window: this
        // service publishes no usage series for the plane.
        quota("Event subscriptions", 20.0)
            .code("L-A59F4C87")
            .describe("The maximum number of event subscriptions"),
        // The DB SUBNET GROUP plane of the account, published under the code the recorded
        // listing states for it and metered the way every resource plane of this service
        // is, at the limit the "Quotas and constraints for Amazon RDS" page publishes for
        // the plane.
        rds_resource_plane("L-48C6BF61", "DB subnet groups", 50.0, "DBSubnetGroups")
            .describe("The maximum number of DB subnet groups"),
        rds_resource_plane("L-DE55804A", "Parameter groups", 50.0, "DBParameterGroups")
            .describe("The maximum number of parameter groups"),
        // The two RDS Data API planes, which AWS publishes as not adjustable. The first
        // MEASURES one request's body rather than counting anything, at the size the Data
        // API's published quotas state for it (the "Data API" quotas of the Amazon RDS
        // User Guide); the second counts the pairs in flight for the account in ONE
        // Region, which is what its sentence states.
        quota("Data API HTTP request body size", 4.0)
            .code("L-D87A28C7")
            .unit("Megabytes")
            .fixed()
            .describe("The maximum size allowed for the HTTP request body."),
        quota("Data API maximum concurrent cluster-secret pairs", 30.0)
            .code("L-E3721453")
            .fixed()
            .describe(
                "The maximum number of unique pairs of Aurora Serverless v1 DB clusters and \
                 secrets in concurrent Data API requests for this account in the current AWS \
                 Region.",
            ),
        // The two further Data API planes the recorded listing states codes for, published
        // as not adjustable like the pair above and with the sentence that listing states
        // for each: the requests against ONE SECRET that may be processed at the same time,
        // and the size the database result set a Data API request returns may reach.
        quota("Data API maximum concurrent requests", 500.0)
            .code("L-E79969BF")
            .fixed()
            .describe(
                "The maximum number of Data API requests to an Aurora Serverless v1 DB \
                 cluster that use the same secret and can be processed at the same time. \
                 Additional requests are queued and processed as in-process requests \
                 complete.",
            ),
        quota("Data API maximum result set size", 1.0)
            .code("L-BDB2F348")
            .unit("Megabytes")
            .fixed()
            .describe(
                "The maximum size of the database result set that can be returned by the \
                 Data API.",
            ),
        // The MANUAL DB INSTANCE SNAPSHOTS of the account, published under the code, at the
        // limit, over the one-hour window, under the `ManualSnapshots` series and with the
        // sentence and the adjustability the recorded listing states for it: the snapshots
        // of single DB INSTANCES an account has taken by hand, beside the per-CLUSTER half
        // of the pair published under `L-9B510759` above.
        rds_resource_plane(
            "L-272F1212",
            "Manual DB instance snapshots",
            100.0,
            "ManualSnapshots",
        )
        .describe("The maximum number of manual DB instance snapshots"),
        // The OPTION-GROUP plane of the account, published under the code, over the window,
        // under the `OptionGroups` series and with the adjustability the recorded listing
        // states for it. That listing states neither the row's limit nor its sentence, so
        // each is the form this service publishes the CLASS in — the limit the "Quotas and
        // constraints for Amazon RDS" page publishes for the plane, and the counted-plane
        // sentence every sourced row of this service carries — and the row is replaced the
        // moment its own can be sourced.
        rds_resource_plane("L-9FA33840", "Option groups", 20.0, "OptionGroups")
            .describe("The maximum number of option groups"),
        // The INTEGRATION plane of the account, published under the code, at the limit, over
        // the window, under the `Integrations` series and with the adjustability the recorded
        // listing states for it — a hard limit, which is the one row of this service's
        // resource planes it reports that way. Its sentence is the counted-plane form above
        // rather than a cited fact, and is replaced the moment its own can be sourced.
        rds_resource_plane("L-CB9BE6F8", "Integrations", 100.0, "Integrations")
            .fixed()
            .describe(
                "The maximum number of integrations allowed in this account in the current \
                 AWS Region",
            ),
        // The IAM-ROLE plane of ONE DB INSTANCE, published under the code, at the limit, over
        // the one-hour window, under the `DBInstanceRoles` series and with the adjustability
        // the recorded listing states for it: the per-INSTANCE half of the pair whose
        // per-CLUSTER half is published under `L-E094F43D` above. Its sentence is that
        // sibling's with this plane named in it, and is replaced the moment its own can be
        // sourced.
        rds_resource_plane(
            "L-DD2301CA",
            "IAM roles per DB instance",
            5.0,
            "DBInstanceRoles",
        )
        .describe("The maximum number of IAM roles associated with a DB instance"),
        // The DB CLUSTER PARAMETER GROUP plane of the account, published under the code and
        // at the limit the recorded listing states for it, metered the way every resource
        // plane of this service is: the per-CLUSTER half of the pair whose DB INSTANCE half
        // is published under `L-DE55804A` above, so it carries that sibling's series form and
        // counted-plane sentence with this plane named in them, each replaced the moment its
        // own can be sourced.
        rds_resource_plane(
            "L-E4C808A8",
            "DB cluster parameter groups",
            50.0,
            "DBClusterParameterGroups",
        )
        .describe("The maximum number of DB cluster parameter groups"),
        // The per-second REQUEST plane of the Aurora Serverless v1 Data API, published under
        // the code, at the limit, over the one-second window, as NOT adjustable and under the
        // `AWS/Usage` CALL COUNT the recorded listing states for it — the rate half of the
        // Data API planes whose concurrency halves are published above. That listing states
        // the name it publishes the plane under, which names the requests per second with no
        // "maximum" in it, and meters the plane under the Data API's OWN `AWS/Usage` service
        // dimension rather than under this service's: the call count is published for the Data
        // API as a whole, which is why its `Resource` dimension is ALL of that API's usage
        // rather than one operation's series. The limit is the one the "Data API" quotas of
        // the Amazon RDS User Guide publish for the plane and the sentence is the form this
        // service's own sourced Data API rows are published in; both are replaced the moment
        // the row's own can be sourced.
        quota("Data API requests per second", 1000.0)
            .code("L-ECDFB241")
            .fixed()
            .period(1, "SECOND")
            .metric(call_count_metric(RDS_DATA_API_USAGE_SERVICE, "All"))
            .describe(
                "The maximum number of requests to the Data API per second allowed for this \
                 account in the current AWS Region. This quota only applies to Amazon Aurora \
                 Serverless v1 clusters.",
            ),
        // The DB SHARD GROUP plane of the account, published under the code, at the limit,
        // over the FIVE-MINUTE window, under the `AWS/Usage` resource count and with the
        // sentence the recorded listing states for it — a count of the account's shard groups
        // rather than one of this service's hourly resource planes. The series that count is
        // published under is the RESOURCE TYPE the groups are counted as, in the singular, and
        // the sentence names the database the groups belong to and the plane they are counted
        // on; both are that listing's rather than worded here.
        quota("DB shard groups", 5.0)
            .code("L-75AC651F")
            .period(5, "MINUTE")
            .metric(usage_metric(
                RDS_USAGE_SERVICE,
                &[
                    ("Class", "None"),
                    ("Resource", "DBShardGroup"),
                    ("Type", "Resource"),
                ],
            ))
            .describe(
                "The maximum number of DB shard groups for Aurora Limitless Database in this \
                 account in the current Region",
            ),
        // The SIZE one Data API JSON response string may reach, published under the code, at
        // the limit, in the MEGABYTES and with the sentence the recorded listing states for it:
        // a measured plane like the request-body and result-set sizes above, so it carries the
        // adjustability this service publishes that class with — a hard limit. Its sentence
        // names the SIMPLIFIED JSON the RDS Data API returns, which is the string the limit is
        // published for.
        quota("Data API maximum size of JSON response string", 10.0)
            .code("L-C0506D15")
            .unit("Megabytes")
            .fixed()
            .describe(
                "The maximum size of the simplified JSON response string returned by the RDS \
                 Data API.",
            ),
        // The DB CLUSTER plane of the account, published under the code, at the limit, over
        // the one-hour window and under the `ResourceCount` series the recorded listing states
        // for it — a resource plane of this service like the instance plane published under
        // `L-7B6409FD` above, so it carries that class's window and metric. Its sentence is
        // that listing's too, which counts the AURORA clusters of the account rather than the
        // DB clusters of every engine.
        rds_resource_plane("L-952B80B8", "DB clusters", 40.0, "DBClusters").describe(
            "The maximum number of Aurora clusters allowed in this account in the current \
             Region",
        ),
        // The AUTHORIZATION plane of one DB SECURITY GROUP, published under the code, with the
        // adjustability — a hard limit — over the one-hour window and under the
        // `AWS/Usage` resource count this service publishes its resource planes with, and with
        // the sentence the recorded listing states for the code, which counts the security
        // group authorizations one DB security group may hold. The series that count is
        // published under is this service's series-name form of the plane's own name, as its
        // other metered planes name theirs, and the limit is the one the "Quotas and
        // constraints for Amazon RDS" page publishes for the plane; both are a form of this
        // catalog rather than published facts, replaced the moment the row's own can be
        // sourced.
        rds_resource_plane(
            "L-AA8B1026",
            "Authorizations per DB security group",
            20.0,
            "AuthorizationsPerDBSecurityGroup",
        )
        .fixed()
        .describe("Number of security group authorizations per DB security group"),
        // The CUSTOM ENGINE VERSION plane of the account, published under the code, at the
        // limit, over the one-hour window and under the `CustomEngineVersions` series the
        // recorded listing states for it — a resource plane of this service, so it carries that
        // class's window and `ResourceCount` metric. Its sentence is not among the data
        // available here, so it carries the counted-plane wording this service's sourced
        // per-account planes are published in, replaced the moment the row's own can be
        // sourced.
        rds_resource_plane(
            "L-A399AC0B",
            "Custom engine versions",
            40.0,
            "CustomEngineVersions",
        )
        .describe(
            "The maximum number of custom engine versions allowed in this account in the \
             current Region",
        ),
        // The storage ALL the account's DB instances may take together, published under the
        // code, at the limit and under the `AllocatedStorage` series the recorded listing
        // states for it: a plane of the account metered like every other resource plane here,
        // so it carries the one-hour window and the `ResourceCount` metric of the class. Its
        // sentence is not among the data available here, so it carries the counted-plane
        // wording of this service's sourced per-account planes, replaced the moment the row's
        // own can be sourced.
        rds_resource_plane(
            "L-7ADDB58A",
            "Total storage for all DB instances",
            100_000.0,
            "AllocatedStorage",
        )
        .describe(
            "The maximum total storage for all DB instances allowed in this account in the \
             current Region",
        ),
        // UNSOURCED BINDING: no source available here names the quota Amazon RDS publishes
        // under `L-732153D0`. The DB SECURITY GROUP plane of the account is the one plane this
        // catalog's sourced rows leave unpublished while publishing what is counted INSIDE it
        // (the authorizations of one such group, under `L-AA8B1026` above), so the code carries
        // that plane rather than resolving to nothing. Its limit is the one the "Quotas and
        // constraints for Amazon RDS" page publishes for the plane and its series the
        // series-name form this service's metered planes carry; both are a form of this catalog
        // rather than published facts, and the row is replaced the moment its own can be
        // sourced.
        rds_resource_plane(
            "L-732153D0",
            "DB security groups",
            25.0,
            "DBSecurityGroups",
        )
        .describe(
            "The maximum number of DB security groups allowed in this account in the current \
             Region",
        ),
    ]
}

/// The name `AWS/Usage` publishes the RDS Data API's call counts under, which is the
/// `Service` dimension of the Data API's metered row.
///
/// SOURCE: the `MetricDimensions` of the `UsageMetric` the recorded default-quota listing of
/// `rds` carries on its Data API rate row, which name the Data API itself rather than the
/// service the quota is published under ([`RDS_USAGE_SERVICE`]). It is the dimension VALUE a
/// client puts in the `GetMetricData` query it builds from `UsageMetric`, so a query built
/// from the service's own name selects no data at all.
const RDS_DATA_API_USAGE_SERVICE: &str = "RDS Data API";
