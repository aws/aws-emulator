// SPDX-License-Identifier: CC0-1.0

//! The dimension VOCABULARY of a data source: which dimension groups a detail
//! read searches on it, and which dimensions of each group it may be asked for.
//!
//! Performance Insights scopes every group name it publishes to the ENGINES that
//! publish it, so the vocabulary a request is judged against is a function of the
//! engine behind the addressed data source and never a flat list of names. Both
//! halves of this model say so:
//!
//! * `GetDimensionKeyDetails$Group` scopes each of the groups a detail read
//!   searches — "db.execution_plan (Amazon RDS and Aurora only)",
//!   "db.lock_snapshot (Aurora only)", "db.query (Amazon DocumentDB only)",
//!   "db.sql (Amazon RDS and Aurora only)" — and `RequestedDimensions` repeats
//!   the scope on each group's dimensions;
//! * `DimensionGroup$Group`, the vocabulary a key LISTING groups activity by,
//!   scopes the same names more finely: "db.sql … (all engines except Amazon
//!   DocumentDB)", "db.plans - The execution plans for the query (only Aurora
//!   PostgreSQL)", "db.query … (only Amazon DocumentDB)".
//!
//! So a group name being in the model's list says nothing about whether the
//! addressed data source publishes it: an Amazon DocumentDB group asked of a
//! MySQL data source names no attribute that data source has, and is refused
//! with the engine-scoped sentence this module words rather than served.
//!
//! The engine itself comes from the record the OWNING database control plane
//! left in the shared data-source directory
//! ([`::service_common::db_data_sources`]), read through
//! [`super::recorded_engine`] — the same record `GetResourceMetadata` projects
//! its features from and `ListAvailableResourceMetrics` scopes its counter
//! catalog by. An identifier that directory holds no record of leaves the engine
//! UNDECIDED, exactly as it does for [`super::service_type_refusal`]: nothing
//! scopes the vocabulary then, so the request is judged against the whole
//! documented list and the refusal names that list instead of an engine this
//! emulator never recorded.
//!
//! Each group also says what a KEY of it is identified by ([`KeySpace`], from
//! `GetDimensionKeyDetails$GroupIdentifier`: "For dimension group db.sql, the
//! group ID is db.sql.id … For the dimension group db.lock_snapshot, the
//! GroupIdentifier is the epoch timestamp when Performance Insights captured the
//! snapshot"), because an id that names no key of the group is refused with
//! [`INVALID_KEY_ID_MESSAGE`] rather than answered.

/// Where the value of one dimension's detail data comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordedDetail {
    /// The text of the statement the group's id identifies, read off the
    /// activity the data source's engine recorded ([`super::activity`]).
    Statement,
    /// Detail data this emulator's engines capture nothing of: an execution plan
    /// and a lock snapshot are captured by the engine's own plan and lock
    /// machinery, which no data plane here runs.
    NotCollected,
}

/// One dimension of a group a detail read searches.
#[derive(Debug)]
pub struct DetailDimension {
    /// The dimension's full name — "the full name includes the group name and
    /// key name" — which is what an answer reports it as.
    pub full_name: &'static str,
    /// The short name `RequestedDimensions` documents beside the full one.
    pub short_name: &'static str,
    /// What fills this dimension's `Value`.
    pub detail: RecordedDetail,
}

/// What a KEY of a dimension group is identified by — the value
/// `GetDimensionKeyDetails$GroupIdentifier` carries — and so whether this
/// emulator can tell that an id names no key of a data source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeySpace {
    /// The id of a STATEMENT the data source's engine ran — "For dimension group
    /// db.sql, the group ID is db.sql.id" — which is the id a key listing
    /// reports for that statement ([`super::activity::stable_id`]). These keys
    /// are the ones this emulator HOLDS, so an id resolving to no statement of
    /// the data source names no key of the group.
    RecordedStatement,
    /// A key captured by engine machinery no data plane here runs: an execution
    /// plan's id, and the "epoch timestamp when Performance Insights captured
    /// the snapshot" a lock snapshot is keyed by. This emulator captures
    /// neither, so it holds no key of that space and no record that an id is
    /// not one either.
    NotCaptured,
}

/// One dimension group `GetDimensionKeyDetails$Group` may name, with the engines
/// that publish it and the dimensions of it `RequestedDimensions` may ask for.
#[derive(Debug)]
pub struct DetailGroup {
    /// The group name, as `Group` documents it.
    pub name: &'static str,
    /// The engines that publish this group.
    publishers: Publishers,
    /// What a key of this group is identified by, as `GroupIdentifier`
    /// documents it.
    keys: KeySpace,
    /// The group's dimensions, in the order an answer reports them.
    pub dimensions: &'static [DetailDimension],
}

impl DetailGroup {
    /// What a key of this group is identified by.
    pub fn keys(&self) -> KeySpace {
        self.keys
    }

    /// The dimension of this group `name` names — its full name or its short
    /// name — or `None` for a name that is not a dimension of this group.
    pub fn dimension(&self, name: &str) -> Option<&DetailDimension> {
        self.dimensions
            .iter()
            .find(|dimension| dimension.full_name == name || dimension.short_name == name)
    }

    /// Whether the engine `engine` publishes this group.
    fn published_by(&self, engine: &str) -> bool {
        self.publishers.publish(engine)
    }

    /// This group's dimensions by their full names, in table order.
    fn full_names(&self) -> Vec<&'static str> {
        self.dimensions
            .iter()
            .map(|dimension| dimension.full_name)
            .collect()
    }

    /// This group's dimensions by the short names `RequestedDimensions`
    /// documents, in table order.
    fn short_names(&self) -> Vec<&'static str> {
        self.dimensions
            .iter()
            .map(|dimension| dimension.short_name)
            .collect()
    }
}

/// Which engines publish a dimension group, as this model's own documentation
/// scopes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Publishers {
    /// "All engines except Amazon DocumentDB" (`DimensionGroup$Group` on
    /// `db.sql`), the same set `GetDimensionKeyDetails$Group` words as "Amazon
    /// RDS and Aurora only": every engine the relational database services run.
    EveryRelationalEngine,
    /// "Aurora only" — any Aurora edition, whichever engine it is compatible
    /// with.
    AuroraEditions,
    /// "only Aurora PostgreSQL": inside the "Amazon RDS and Aurora only" scope
    /// of `GetDimensionKeyDetails$Group`, the engine `DimensionGroup$Group`
    /// names as the one publishing execution plans.
    AuroraPostgres,
    /// "only Amazon DocumentDB".
    DocumentDb,
}

impl Publishers {
    /// Whether this set of engines holds `engine`, the `Engine` value the owning
    /// control plane persisted for the data source.
    fn publish(self, engine: &str) -> bool {
        let engine = engine.to_ascii_lowercase();
        match self {
            Self::EveryRelationalEngine => !is_documentdb(&engine),
            Self::AuroraEditions => is_aurora(&engine),
            Self::AuroraPostgres => is_aurora(&engine) && is_postgres(&engine),
            Self::DocumentDb => is_documentdb(&engine),
        }
    }
}

/// The `Engine` value Amazon DocumentDB's control plane persists for a cluster
/// and for the instances in it.
const DOCUMENTDB_ENGINE: &str = "docdb";

/// Whether `engine` is the Amazon DocumentDB engine.
fn is_documentdb(engine: &str) -> bool {
    engine == DOCUMENTDB_ENGINE
}

/// Whether `engine` is an Aurora edition.
///
/// The database control planes persist an Aurora edition under an `Engine` value
/// that names Aurora first (`aurora`, `aurora-mysql`, `aurora-postgresql`),
/// which is what distinguishes an Aurora cluster's engine from the Amazon RDS
/// engine it is compatible with (`mysql`, `postgres`).
fn is_aurora(engine: &str) -> bool {
    engine == "aurora" || engine.starts_with("aurora-")
}

/// Whether `engine` is a PostgreSQL engine — Amazon RDS for PostgreSQL
/// (`postgres`) or the Aurora PostgreSQL-compatible edition
/// (`aurora-postgresql`).
fn is_postgres(engine: &str) -> bool {
    engine == "postgres" || engine.ends_with("postgresql")
}

/// The dimension groups a detail read searches, with the dimensions of each and
/// the engines that publish it.
///
/// SOURCE: this service's own model documentation —
///
/// ```text
/// smithy_query(query="doc",shape="GetDimensionKeyDetailsRequest",member="Group")
/// smithy_query(query="doc",shape="GetDimensionKeyDetailsRequest",member="RequestedDimensions")
/// smithy_query(query="doc",shape="DimensionGroup",member="Group")
/// ```
///
/// — the first naming the four group names a detail read searches and the
/// engines each is permitted on, the second naming each group's dimension by its
/// full name and by the short name a request may use instead, and the third
/// scoping the same groups by engine where it is narrower than "Amazon RDS and
/// Aurora" (it is execution plans that it narrows: "db.plans - The execution
/// plans for the query (only Aurora PostgreSQL)").
///
/// Held in the order the `Group` documentation lists them, which is the order a
/// refusal names the groups an engine does publish.
const DOCUMENTED_DETAIL_GROUPS: &[DetailGroup] = &[
    DetailGroup {
        name: "db.execution_plan",
        publishers: Publishers::AuroraPostgres,
        keys: KeySpace::NotCaptured,
        dimensions: &[DetailDimension {
            full_name: "db.execution_plan.raw_plan",
            short_name: "raw_plan",
            detail: RecordedDetail::NotCollected,
        }],
    },
    DetailGroup {
        name: "db.lock_snapshot",
        publishers: Publishers::AuroraEditions,
        keys: KeySpace::NotCaptured,
        dimensions: &[DetailDimension {
            full_name: "db.lock_snapshot.lock_trees",
            short_name: "lock_trees",
            detail: RecordedDetail::NotCollected,
        }],
    },
    DetailGroup {
        name: "db.query",
        publishers: Publishers::DocumentDb,
        keys: KeySpace::RecordedStatement,
        dimensions: &[DetailDimension {
            full_name: "db.query.statement",
            short_name: "statement",
            detail: RecordedDetail::Statement,
        }],
    },
    DetailGroup {
        name: "db.sql",
        publishers: Publishers::EveryRelationalEngine,
        keys: KeySpace::RecordedStatement,
        dimensions: &[DetailDimension {
            full_name: "db.sql.statement",
            short_name: "statement",
            detail: RecordedDetail::Statement,
        }],
    },
];

/// The dimension groups a detail read admits for ONE data source, and the engine
/// that decided them when this emulator holds a record of it.
#[derive(Debug)]
pub struct PublishedDetailGroups {
    /// The engine the owning control plane recorded for the data source, or
    /// `None` when the directory holds no record of it.
    engine: Option<String>,
    /// The groups that engine publishes — every documented group when the engine
    /// is undecided.
    groups: Vec<&'static DetailGroup>,
}

/// The dimension groups a detail read admits for a data source running `engine`,
/// or — with no engine on record — the whole documented vocabulary.
///
/// Every relational engine publishes `db.sql` and Amazon DocumentDB publishes
/// `db.query`, so the admitted set is never empty: a data source always has one
/// group whose attributes a client can retrieve.
pub fn published_detail_groups(engine: Option<&str>) -> PublishedDetailGroups {
    let groups = match engine {
        Some(engine) => DOCUMENTED_DETAIL_GROUPS
            .iter()
            .filter(|group| group.published_by(engine))
            .collect(),
        None => DOCUMENTED_DETAIL_GROUPS.iter().collect(),
    };
    PublishedDetailGroups {
        engine: engine.map(str::to_string),
        groups,
    }
}

impl PublishedDetailGroups {
    /// The group `name` names, when the data source publishes it; `None` for a
    /// name it does not publish, whether the service publishes it for another
    /// engine or for none at all.
    pub fn group(&self, name: &str) -> Option<&'static DetailGroup> {
        self.groups.iter().copied().find(|group| group.name == name)
    }

    /// The group names this data source publishes, in the order `Group`
    /// documents them.
    pub fn group_names(&self) -> Vec<&'static str> {
        self.groups.iter().map(|group| group.name).collect()
    }

    /// The sentence a `Group` this data source does not publish is refused with,
    /// under the modelled `InvalidArgumentException` (HTTP 400).
    ///
    /// With the engine on record the refusal is the engine-scoped one: it states
    /// that the group is not supported, names the engine the detail read was
    /// asked of and the groups that engine does publish, and ends with the
    /// remediation naming the group(s) to retry with — the engine and the group
    /// names both read off the resolved data source, never off the offending
    /// value. With no engine on record nothing scopes the vocabulary, so the
    /// refusal states the value it did not recognise and the group names the
    /// member documents, the same shape this service's other vocabulary refusals
    /// have.
    pub fn unsupported_group_message(&self, requested: &str) -> String {
        let names = self.group_names();
        match &self.engine {
            Some(engine) if !names.is_empty() => format!(
                "The specified group isn't supported. GetDimensionKeyDetails for engine \
                 {engine} supports only the {} dimension groups. Set Group to {}, and try \
                 again.",
                names.join(", "),
                quoted_alternatives(&names),
            ),
            _ => format!(
                "{requested} group is unknown. Valid values are: {}",
                documented_group_names().join(", ")
            ),
        }
    }

    /// The sentence a `RequestedDimensions` entry that is not a dimension of
    /// `group` is refused with, under the same modelled error.
    ///
    /// With the engine on record the refusal names the engine and the dimensions
    /// it publishes within the group, and ends with the remediation naming both
    /// the short and the full form the member documents for them. With no engine
    /// on record it states the entry it did not recognise and then the names the
    /// group admits.
    pub fn unsupported_dimension_message(&self, group: &DetailGroup, requested: &str) -> String {
        let full = bracketed(&group.full_names());
        match &self.engine {
            Some(engine) => format!(
                "The specified dimensions aren't supported. GetDimensionKeyDetails for engine \
                 {engine} supports only the {full} dimensions. Set RequestedDimensions to \
                 \"{}\" or \"{full}\", and try again.",
                bracketed(&group.short_names()),
            ),
            None => {
                let valid: Vec<&str> = group
                    .dimensions
                    .iter()
                    .flat_map(|dimension| [dimension.full_name, dimension.short_name])
                    .collect();
                format!(
                    "{requested} dimension is unknown. Valid values are: {}",
                    valid.join(", ")
                )
            }
        }
    }
}

/// The sentence a `GroupIdentifier` that names no key of the group on the
/// addressed data source is refused with, under the modelled
/// `InvalidArgumentException` (HTTP 400).
///
/// Entirely FIXED text, as the service words it: it states that the key id is
/// not valid and takes nothing from the request — neither the id, nor the group
/// it was asked under, nor the data source — so one sentence answers every id
/// that names no key, whatever its form.
pub const INVALID_KEY_ID_MESSAGE: &str = "This Key ID is not valid.";

/// Every group name a detail read searches for SOME engine, in the order `Group`
/// documents them.
fn documented_group_names() -> Vec<&'static str> {
    DOCUMENTED_DETAIL_GROUPS
        .iter()
        .map(|group| group.name)
        .collect()
}

/// `values` as the alternatives a remediation clause offers: each quoted, joined
/// by "or".
fn quoted_alternatives(values: &[&str]) -> String {
    values
        .iter()
        .map(|value| format!("\"{value}\""))
        .collect::<Vec<String>>()
        .join(" or ")
}

/// `values` as the bracketed list the service names a member's list value by.
fn bracketed(values: &[&str]) -> String {
    format!("[{}]", values.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the dimension groups a detail read admits are the ones the data
    /// source's ENGINE publishes — `db.sql` on every relational engine,
    /// `db.query` on Amazon DocumentDB only, `db.lock_snapshot` on the Aurora
    /// editions and `db.execution_plan` on Aurora PostgreSQL.
    #[test]
    fn each_engine_publishes_the_groups_the_model_scopes_to_it() {
        // The rows span the engine values the database control planes persist:
        // both engine families Amazon RDS runs, the Aurora editions of each, an
        // engine neither this issue nor the counter catalogs cite
        // (`oracle-ee`, `sqlserver-ex`, `mariadb`), the engine case a control
        // plane could store, and Amazon DocumentDB.
        let rows: &[(&str, &[&str])] = &[
            ("mysql", &["db.sql"]),
            ("mariadb", &["db.sql"]),
            ("postgres", &["db.sql"]),
            ("oracle-ee", &["db.sql"]),
            ("sqlserver-ex", &["db.sql"]),
            ("db2-ae", &["db.sql"]),
            ("MySQL", &["db.sql"]),
            ("aurora", &["db.lock_snapshot", "db.sql"]),
            ("aurora-mysql", &["db.lock_snapshot", "db.sql"]),
            (
                "aurora-postgresql",
                &["db.execution_plan", "db.lock_snapshot", "db.sql"],
            ),
            ("docdb", &["db.query"]),
            ("DOCDB", &["db.query"]),
        ];

        for (engine, published) in rows {
            let admitted = published_detail_groups(Some(engine));
            assert_eq!(
                admitted.group_names(),
                *published,
                "case the engine {engine}: expected the groups it publishes, got {:?}",
                admitted.group_names()
            );
            // Every documented group it does NOT publish is admitted by no
            // lookup, and every one it does is.
            for group in documented_group_names() {
                assert_eq!(
                    admitted.group(group).is_some(),
                    published.contains(&group),
                    "case the engine {engine} / the group {group}: expected published = {}, \
                     got {:?}",
                    published.contains(&group),
                    admitted.group(group).map(|found| found.name)
                );
            }
        }
    }

    /// RULE: with no engine on record the vocabulary is undecided, so every
    /// documented group is admitted rather than refused.
    #[test]
    fn an_engine_this_emulator_did_not_record_decides_nothing() {
        let admitted = published_detail_groups(None);
        assert_eq!(
            admitted.group_names(),
            vec![
                "db.execution_plan",
                "db.lock_snapshot",
                "db.query",
                "db.sql"
            ],
            "case no engine on record: expected the whole documented vocabulary, got {:?}",
            admitted.group_names()
        );
    }

    /// RULE: the refusal of a group the data source does not publish names the
    /// engine it was asked of and the groups that engine publishes, and the
    /// remediation names the group(s) to retry with.
    #[test]
    fn the_group_refusal_names_the_engine_and_the_groups_it_publishes() {
        // The rows differ in how many groups the engine publishes, which is what
        // the sentence's list and its remediation clause vary along.
        let rows: &[(&str, &str, &str)] = &[
            (
                "mysql",
                "db.wait_event",
                "The specified group isn't supported. GetDimensionKeyDetails for engine mysql \
                 supports only the db.sql dimension groups. Set Group to \"db.sql\", and try \
                 again.",
            ),
            (
                "docdb",
                "db.sql",
                "The specified group isn't supported. GetDimensionKeyDetails for engine docdb \
                 supports only the db.query dimension groups. Set Group to \"db.query\", and \
                 try again.",
            ),
            (
                "aurora-mysql",
                "db.query",
                "The specified group isn't supported. GetDimensionKeyDetails for engine \
                 aurora-mysql supports only the db.lock_snapshot, db.sql dimension groups. Set \
                 Group to \"db.lock_snapshot\" or \"db.sql\", and try again.",
            ),
        ];

        for (engine, requested, expected) in rows {
            let message = published_detail_groups(Some(engine)).unsupported_group_message(requested);
            assert_eq!(
                message, *expected,
                "case the engine {engine} asked for {requested}: expected the engine-scoped \
                 refusal, got {message:?}"
            );
        }

        // With no engine on record the refusal names the documented vocabulary.
        let undecided = published_detail_groups(None).unsupported_group_message("db.wait_event");
        assert_eq!(
            undecided,
            "db.wait_event group is unknown. Valid values are: db.execution_plan, \
             db.lock_snapshot, db.query, db.sql",
            "case no engine on record: expected the documented vocabulary named, got \
             {undecided:?}"
        );
    }

    /// RULE: the refusal of a dimension outside the group names the engine and
    /// the dimensions it publishes within that group, in both the short and the
    /// full form the member documents.
    #[test]
    fn the_dimension_refusal_names_the_engine_and_the_dimensions_of_the_group() {
        let admitted = published_detail_groups(Some("mysql"));
        let group = admitted
            .group("db.sql")
            .expect("case a MySQL data source: it publishes db.sql");
        let message = admitted.unsupported_dimension_message(group, "db.sql.tokenized_id");
        assert_eq!(
            message,
            "The specified dimensions aren't supported. GetDimensionKeyDetails for engine mysql \
             supports only the [db.sql.statement] dimensions. Set RequestedDimensions to \
             \"[statement]\" or \"[db.sql.statement]\", and try again.",
            "case a dimension outside db.sql on mysql: expected the engine-scoped refusal, got \
             {message:?}"
        );

        let undecided = published_detail_groups(None);
        let group = undecided
            .group("db.query")
            .expect("case no engine on record: every documented group is admitted");
        let message = undecided.unsupported_dimension_message(group, "db.sql.statement");
        assert_eq!(
            message,
            "db.sql.statement dimension is unknown. Valid values are: db.query.statement, \
             statement",
            "case no engine on record: expected the group's own dimension names, got \
             {message:?}"
        );
    }

    /// RULE: a group's KEY is identified by what `GroupIdentifier` documents for
    /// it — a statement's id for the statement groups, which this emulator
    /// holds, and something its engines capture nothing of for the plan and
    /// snapshot groups.
    #[test]
    fn each_group_is_keyed_by_what_the_member_documents_for_it() {
        let admitted = published_detail_groups(None);
        let rows: &[(&str, KeySpace)] = &[
            ("db.sql", KeySpace::RecordedStatement),
            ("db.query", KeySpace::RecordedStatement),
            ("db.execution_plan", KeySpace::NotCaptured),
            ("db.lock_snapshot", KeySpace::NotCaptured),
        ];
        for (group, keys) in rows {
            let found = admitted
                .group(group)
                .expect("every row names a documented group")
                .keys();
            assert_eq!(
                found, *keys,
                "case the group {group}: expected keys {keys:?}, got {found:?}"
            );
        }
    }

    /// RULE: a dimension is named by its full name or by the documented short
    /// name, and by nothing else.
    #[test]
    fn a_group_dimension_answers_to_its_full_and_short_name() {
        let admitted = published_detail_groups(None);
        // Each row is a group, a name a request may use for its dimension, and
        // whether the group holds it.
        let rows: &[(&str, &str, bool)] = &[
            ("db.sql", "db.sql.statement", true),
            ("db.sql", "statement", true),
            ("db.sql", "db.sql.id", false),
            ("db.sql", "Statement", false),
            ("db.query", "db.query.statement", true),
            ("db.query", "statement", true),
            ("db.execution_plan", "db.execution_plan.raw_plan", true),
            ("db.execution_plan", "raw_plan", true),
            ("db.execution_plan", "statement", false),
            ("db.lock_snapshot", "db.lock_snapshot.lock_trees", true),
            ("db.lock_snapshot", "lock_trees", true),
            ("db.lock_snapshot", "db.lock_snapshot.lock_tree", false),
        ];

        for (group, name, held) in rows {
            let found = admitted
                .group(group)
                .expect("every row names a documented group")
                .dimension(name);
            assert_eq!(
                found.is_some(),
                *held,
                "case the group {group} asked for {name}: expected held = {held}, got {found:?}"
            );
        }
    }
}
