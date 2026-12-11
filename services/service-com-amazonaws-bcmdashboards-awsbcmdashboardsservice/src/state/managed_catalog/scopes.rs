// SPDX-License-Identifier: CC0-1.0

//! The parts of a bill the catalog's panels narrow to.
//!
//! A managed dashboard is published for one family of spend, and each of its panels states
//! that scope the same way: an `Expression` over one `Dimension`'s values
//! (`panels::dimension_filter`). The service lists below are the values the recorded
//! `SERVICE` filters of the compute, database and EC2 panels carry, so the family a panel
//! covers is written here once and shared by every panel of that dashboard rather than
//! repeated per panel.

/// The `SERVICE` dimension values the compute panels narrow to, as the recorded compute
/// panels' own filter lists them.
pub(super) const COMPUTE_SERVICES: [&str; 12] = [
    "Amazon EC2 Container Registry (ECR)",
    "Amazon Elastic Container Service for Kubernetes",
    "EC2 - Other",
    "Amazon Elastic Compute Cloud - Compute",
    "Amazon Elastic Container Service",
    "AWS Lambda",
    "AWS App Runner",
    "Amazon Lightsail",
    "Amazon Elastic Container Registry Public",
    "AWS Parallel Computing Service",
    "Amazon EKS Anywhere",
    "AWS Outposts",
];

/// The `SERVICE` dimension values the database panels narrow to, as the recorded database
/// panels' own filter lists them.
pub(super) const DATABASE_SERVICES: [&str; 13] = [
    "Amazon Relational Database Service",
    "Amazon DynamoDB",
    "Amazon ElastiCache",
    "Amazon OpenSearch Service",
    "Amazon Redshift",
    "Amazon MemoryDB",
    "Amazon DocumentDB (with MongoDB compatibility)",
    "Amazon Neptune",
    "Amazon Keyspaces (for Apache Cassandra)",
    "Amazon Timestream",
    "AWS Database Migration Service",
    "Aurora DSQL",
    "Oracle Database@AWS",
];

/// The compute services a Savings Plan can COVER, in the order the catalog publishes them, as
/// the recorded compute Savings-Plans-coverage panel's own filter lists them.
///
/// A coverage panel is only defined over the usage the commitment it reports can apply to, so
/// it names those services rather than the whole family of compute services the dashboard
/// publishing it covers ([`COMPUTE_SERVICES`]).
pub(super) const SAVINGS_PLANS_COMPUTE_SERVICES: [&str; 5] = [
    "Amazon Elastic Compute Cloud - Compute",
    "Amazon EC2 Container Service",
    "Amazon Elastic Container Service",
    "Amazon Elastic Container Service for Kubernetes",
    "AWS Lambda",
];

/// The database services a Savings Plan can COVER, in the order the catalog publishes them, as
/// the recorded database Savings-Plans-coverage panel's own filter lists them: the eligible
/// part of [`DATABASE_SERVICES`].
pub(super) const SAVINGS_PLANS_DATABASE_SERVICES: [&str; 10] = [
    "Amazon Relational Database Service",
    "Amazon DynamoDB",
    "Amazon ElastiCache",
    "Amazon OpenSearch Service",
    "Amazon DocumentDB (with MongoDB compatibility)",
    "Amazon Neptune",
    "Amazon Keyspaces (for Apache Cassandra)",
    "Amazon Timestream",
    "AWS Database Migration Service",
    "Aurora DSQL",
];

/// The `SERVICE` dimension values the EC2 panels narrow to, as the recorded EC2 panels' own
/// filter lists them: the instances, what they are billed beside, and the registry their
/// images come from.
pub(super) const EC2_SERVICES: [&str; 3] = [
    "Amazon EC2 Container Registry (ECR)",
    "EC2 - Other",
    "Amazon Elastic Compute Cloud - Compute",
];

/// The `SERVICE` dimension values the compute entry's by-account panel narrows to, in the
/// order that panel's own recorded filter lists them: the same three EC2 charges as
/// [`EC2_SERVICES`], whose own order is the one the reservation entry's panels list them in.
///
/// A panel publishes its scope as a modelled LIST, so position is part of what it publishes
/// and two panels narrowed to the same charges can still list them differently — which is why
/// each order is written out rather than shared.
pub(super) const EC2_SERVICES_BY_ACCOUNT: [&str; 3] = [
    "Amazon EC2 Container Registry (ECR)",
    "Amazon Elastic Compute Cloud - Compute",
    "EC2 - Other",
];

/// The instance usage a reservation covers, as the recorded reservation-coverage and
/// reservation-utilization panels' own filter states it: the compute charge of Amazon EC2
/// alone.
pub(super) const EC2_COMPUTE_SERVICE: [&str; 1] = ["Amazon Elastic Compute Cloud - Compute"];

/// The relational-database charge the recorded RDS panels narrow to, as the recorded
/// cost-by-instance-type panel of the reservation entry lists it.
pub(super) const RDS_SERVICE: [&str; 1] = ["Amazon Relational Database Service"];

/// The in-memory-cache charge the second database reservation panel of the catalog narrows
/// to, named as a bill spells it: a reservation (a reserved node) is sold for this charge as
/// well, so the catalog reports its coverage and utilization beside the relational one.
pub(super) const ELASTICACHE_SERVICE: [&str; 1] = ["Amazon ElastiCache"];

/// The managed-Redis charge the reservation entry's sixth pair of panels narrows to, named as
/// a bill spells it: a reservation (a reserved node) is sold for this charge too, so the
/// catalog reports its cost and its coverage beside the other five.
pub(super) const MEMORYDB_SERVICE: [&str; 1] = ["Amazon MemoryDB"];

/// The data-warehouse charge the recorded Redshift panels of the reservation entry narrow to,
/// named as a bill spells it: a reservation (a reserved node) is sold for this charge, so the
/// catalog reports its cost and its coverage beside the EC2 and relational ones.
pub(super) const REDSHIFT_SERVICE: [&str; 1] = ["Amazon Redshift"];

/// The search-and-analytics charge the recorded OpenSearch panels of the reservation entry
/// narrow to, as their own filter names it: a reservation (a reserved instance) is sold for
/// this charge, so the catalog reports its cost and its coverage beside the EC2, relational
/// and data-warehouse ones.
pub(super) const OPENSEARCH_SERVICE: [&str; 1] = ["Amazon OpenSearch Service"];

/// The machine-learning service whose own Savings Plans the catalog reports beside the
/// compute ones, named as a bill spells it.
pub(super) const SAGEMAKER_SERVICE: [&str; 1] = ["Amazon SageMaker"];

/// The container services inside [`COMPUTE_SERVICES`] are not published on a panel of their
/// own; the instance hours a compute usage panel reports are selected by the
/// `USAGE_TYPE_GROUP` a bill files them under, which is the value below.
pub(super) const EC2_RUNNING_HOURS_USAGE_TYPE_GROUP: [&str; 1] = ["EC2: Running Hours"];

/// The `PURCHASE_TYPE` dimension values the purchase-scoped panels narrow to, as a bill
/// spells them and in the order each panel's own recorded filter lists them: on-demand usage
/// for the panel reporting flexible spend, and the two discounted ways compute capacity is
/// bought — a Savings Plan and the spot market — for the by-account panel, whose amortized
/// reading spreads a plan's up-front commitment across the months it covers.
pub(super) const PURCHASE_TYPE_ON_DEMAND: [&str; 1] = ["On Demand Instances"];
pub(super) const PURCHASE_TYPE_SAVINGS_PLANS_AND_SPOT: [&str; 2] =
    ["Savings Plans", "Spot Instances"];

/// The `SAVINGS_PLANS_TYPE` dimension value each kind of Savings Plan is filed under, as the
/// recorded utilization panels of the commitments carry it.
///
/// A utilization panel reports how far the commitments it names are used, so it is narrowed to
/// the kinds of plan it reports rather than to the services those plans happen to cover: a
/// plan of such a kind is the thing being used up, and the usage it applies to is the coverage
/// reading's subject instead. The panel the COMPUTE entry publishes for the compute
/// commitments names BOTH kinds of plan sold for compute usage, in the order its own filter
/// lists them, while the Savings Plans entry publishes it narrowed to the compute kind alone.
pub(super) const SAVINGS_PLANS_TYPE_COMPUTE: [&str; 1] = ["ComputeSavingsPlans"];
pub(super) const SAVINGS_PLANS_TYPE_COMPUTE_AND_EC2_INSTANCE: [&str; 2] =
    ["ComputeSavingsPlans", "EC2InstanceSavingsPlans"];
pub(super) const SAVINGS_PLANS_TYPE_EC2_INSTANCE: [&str; 1] = ["EC2InstanceSavingsPlans"];
pub(super) const SAVINGS_PLANS_TYPE_SAGEMAKER: [&str; 1] = ["SageMakerSavingsPlans"];
pub(super) const SAVINGS_PLANS_TYPE_DATABASE: [&str; 1] = ["DatabaseSavingsPlans"];
