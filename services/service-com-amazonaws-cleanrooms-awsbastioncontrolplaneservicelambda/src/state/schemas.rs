// SPDX-License-Identifier: CC0-1.0

//! The SCHEMAS a collaboration holds — the relations its members contributed to it.
//!
//! A schema is "a relation within a collaboration" (model shape `Schema`), and no
//! operation creates one: a member contributes a relation by associating a configured
//! table of its own with its membership, so the relation a collaboration holds under a
//! name IS the configured table association of that name in one of the collaboration's
//! memberships, read together with the configured table it refers to. Everything a
//! schema reports is therefore derived from those two stored records and the analysis
//! rules each of them holds — [`CleanRoomsState::schema_source`] resolves the name,
//! [`CleanRoomsState::schema_view`] projects the pair onto the modelled shape — so a
//! schema is never stored a second time and cannot drift from the resources it describes.
//!
//! Of the `SchemaStatusReasonCode` catalog, this slice reports the ONE reason it can observe
//! from the two stored records — a configured table holding no analysis rule at all; the
//! others name conditions nothing here models (an unpopulated ID mapping table, an
//! unconfigured differential-privacy policy, an intermediate table's own states), so a
//! relation this slice reports READY is READY as far as those two records go.

use super::*;

/// `SchemaType` values this slice produces (model shape `SchemaType`: TABLE |
/// ID_MAPPING_TABLE | INTERMEDIATE_TABLE).
///
/// A relation a configured table association contributes is a TABLE; the other two
/// values belong to the ID mapping tables and intermediate tables, which are schemas of
/// their own resources rather than of an association.
pub const SCHEMA_TYPE_TABLE: &str = "TABLE";

/// `SchemaStatus` values (model shape `SchemaStatus`: READY | NOT_READY). READY means
/// "based on the schema analysis rule, queries of the given analysis rule type are
/// properly configured to run queries on this schema" (model shape `SchemaStatusDetail`).
pub const SCHEMA_STATUS_READY: &str = "READY";
/// See [`SCHEMA_STATUS_READY`].
pub const SCHEMA_STATUS_NOT_READY: &str = "NOT_READY";

/// The `AnalysisType` a relation's status is evaluated for (model shape `AnalysisType`:
/// DIRECT_ANALYSIS | ADDITIONAL_ANALYSIS): a configured table association's relation is
/// the one a protected query reads directly, which is what DIRECT_ANALYSIS names.
pub const ANALYSIS_TYPE_DIRECT_ANALYSIS: &str = "DIRECT_ANALYSIS";

/// `SchemaStatusReasonCode` for a relation whose configured table holds no analysis rule
/// at all, so no analysis of it is configured (model shape `SchemaStatusReasonCode`).
pub const SCHEMA_STATUS_REASON_ANALYSIS_RULE_MISSING: &str = "ANALYSIS_RULE_MISSING";

/// The one `SchemaConfiguration` the model declares (model shape `SchemaConfiguration`:
/// DIFFERENTIAL_PRIVACY) — reported for an analysis rule type whose stored policy
/// configures differential privacy.
pub const SCHEMA_CONFIGURATION_DIFFERENTIAL_PRIVACY: &str = "DIFFERENTIAL_PRIVACY";

/// The resource type a schema's 404 reports, named the same way as
/// [`RESOURCE_TYPE_ANALYSIS_TEMPLATE`]: the model's `ResourceType` catalog names no
/// schema, so the refusal reports the type of the resource that was not found rather
/// than one of the four that is not it.
pub const RESOURCE_TYPE_SCHEMA: &str = "SCHEMA";

/// The type a schema reports for an allowed column whose underlying table declares none
/// to this service.
///
/// `Column$type` is "the type of the column" of the relation, and the service learns it
/// from the dataset the configured table points at
/// ([`super::underlying_column_types`]). Where that dataset is in a store this emulator
/// holds no schema of — an Athena or a Databricks reference — or the dataset declares no
/// type for the column, this value is reported instead: the catalog-independent type a
/// column of unknown physical type reads as. It is the emulator's own choice, not a value
/// AWS publishes.
pub const UNDECLARED_COLUMN_TYPE: &str = "string";

/// The relation name a requested table alias DENOTES: the alias folded to lower case.
///
/// A relation's alias is the name a protected query refers to it by ("the schema relation is
/// referred to by this name when queried by a protected query", model shape `Schema$name`),
/// which is a SQL relation name, and this API states that name in the refusals it answers a
/// lookup of an alias with — so a lookup of `Orders` reports no relation `orders`. The fold
/// is ASCII, which is the whole alphabet `TableAlias` admits
/// (`smithy_query(query="shape",shape="TableAlias")`: letters, digits, `_`, spaces and
/// hyphens).
///
/// The lookup itself still compares the alias as STORED ([`CleanRoomsState::schema_source`]):
/// this is how the name is stated back, not which relation resolves.
pub fn relation_named(alias: &str) -> String {
    alias.to_ascii_lowercase()
}

/// The message a schema lookup reports when the collaboration holds no relation under
/// the requested name.
///
/// The sentence names the PAIR that resolved to nothing, each half labelled by the member
/// it came from and the collaboration first: a relation's name is unique within ONE
/// collaboration ("the schema relation is referred to by this name when queried by a
/// protected query"), so the collaboration is what says the lookup failed in that
/// collaboration's namespace rather than that the name exists nowhere. Both variable parts
/// are the request's `collaborationIdentifier` and the relation name its `name` denotes
/// ([`relation_named`]), and the sentence is not terminated.
pub fn schema_not_found_message(name: &str, collaboration_id: &str) -> String {
    format!(
        "No such schema with collaborationId: {collaboration_id} and name: {}",
        relation_named(name)
    )
}

/// The explanation [`SCHEMA_STATUS_REASON_ANALYSIS_RULE_MISSING`] carries: the data
/// provider has not configured an analysis rule on the configured table behind the
/// relation, so nothing may be analysed on it yet.
pub const SCHEMA_ANALYSIS_RULE_MISSING_MESSAGE: &str =
    "The configured table behind this schema has no analysis rule, so no analysis of it \
     is configured.";

impl ComAmazonawsCleanroomsAwsbastioncontrolplaneservicelambdaState {
    /// The configured table association that contributes the relation `name` to
    /// `collaboration_id`, if the collaboration holds one.
    ///
    /// A relation reaches a collaboration through a membership IN that collaboration, so
    /// the association is resolved through its membership rather than through the
    /// `(membership, alias)` index: a name is unique within one membership, and the
    /// collaboration is what the caller addressed. Associations are visited in creation
    /// order, so two memberships that contributed one name resolve to the relation that
    /// reached the collaboration first, whichever order the maps happen to iterate in.
    pub fn schema_source(
        &self,
        collaboration_id: &str,
        name: &str,
    ) -> Option<&ConfiguredTableAssociation> {
        self.schema_sources(collaboration_id)
            .find(|association| association.name == name)
    }

    /// EVERY relation `collaboration_id` holds, in creation order — the same resolution
    /// [`Self::schema_source`] takes for one name, asked of the whole collaboration.
    ///
    /// One source, so what a listing reports and what a read resolves are the same set of
    /// relations: a relation leaves the collaboration the moment the association that
    /// contributes it does, for both. A name identifies ONE relation of a collaboration ("the
    /// schema relation is referred to by this name when queried by a protected query"), so
    /// where two of its memberships hold an association under one alias this yields the one
    /// that reached the collaboration first — exactly the one a read of that name resolves.
    pub fn schema_sources<'state>(
        &'state self,
        collaboration_id: &str,
    ) -> impl Iterator<Item = &'state ConfiguredTableAssociation> {
        let collaboration_id = collaboration_id.to_string();
        let mut named = HashSet::new();
        self.configured_table_associations_in_order()
            .filter(move |association| {
                self.memberships
                    .get(&association.membership_id)
                    .is_some_and(|membership| membership.collaboration_id == collaboration_id)
            })
            .filter(move |association| named.insert(association.name.clone()))
    }

    /// Whether `collaboration_id` holds a relation under ANY of `names`.
    ///
    /// The same resolution [`Self::schema_source`] takes — a relation reaches a
    /// collaboration through a membership IN that collaboration — asked of a SET of names
    /// rather than of one: the stored associations are walked ONCE and each one's name is
    /// looked up in `names`, so the work is bounded by the associations the store holds
    /// (`MAX_CONFIGURED_TABLE_ASSOCIATIONS`) and does not multiply by how many relations
    /// the caller asks about.
    pub fn holds_any_relation_named(
        &self,
        collaboration_id: &str,
        names: &HashSet<&str>,
    ) -> bool {
        !names.is_empty()
            && self
                .configured_table_associations_in_order()
                .any(|association| {
                    names.contains(association.name.as_str())
                        && self
                            .memberships
                            .get(&association.membership_id)
                            .is_some_and(|membership| {
                                membership.collaboration_id == collaboration_id
                            })
                })
    }

    /// The account that holds the membership `membership_id`, as the membership index
    /// records it: that index is keyed by `(collaboration id, account id)`, so the owner
    /// of a membership is read from stored state rather than assumed. `None` when the
    /// store holds no membership under that id.
    pub fn membership_owner(&self, membership_id: &str) -> Option<&str> {
        self.membership_by_collaboration
            .iter()
            .find(|(_, id)| id.as_str() == membership_id)
            .map(|((_, account_id), _)| account_id.as_str())
    }

    /// The modelled `Schema` for the relation `association` contributes to `record`.
    ///
    /// Every member is read from the two stored records: the relation's identity and its
    /// timestamps from the ASSOCIATION (the relation exists because that association
    /// does), the columns, the analysis methods and the analysis rule types from the
    /// CONFIGURED TABLE the association refers to, and the collaboration's own identity
    /// from `record`. `region` is the one the request was signed for, so the schema's
    /// `resourceArn` is minted in the same region as the association it names.
    pub fn schema_view(
        &self,
        record: &CollaborationRecord,
        association: &ConfiguredTableAssociation,
        region: &str,
        column_types: &HashMap<String, String>,
    ) -> Schema {
        // An association refers to one configured table; a table the store no longer
        // holds contributes no columns and no analysis rules rather than making the
        // relation unreadable.
        let table = self.configured_tables.get(&association.configured_table_id);
        Schema {
            columns: schema_columns(table, column_types),
            // "The partition keys for the dataset underlying this schema": a partition
            // key is a property of that dataset's catalog entry, which no Clean Rooms
            // request declares to this service, so the relation reports none.
            partition_keys: Vec::new(),
            analysis_rule_types: table
                .map(|table| table.analysis_rule_types.clone())
                .unwrap_or_default(),
            analysis_method: table.map(|table| table.analysis_method.clone()),
            selected_analysis_methods: table
                .and_then(|table| table.selected_analysis_methods.clone()),
            // "The unique account ID for the Amazon Web Services account that owns the
            // schema": the data provider is the account holding the membership the
            // association was created under, which is what the membership index records.
            creator_account_id: match self.membership_owner(&association.membership_id) {
                Some(account_id) => account_id.to_string(),
                None => caller_account_id().to_string(),
            },
            name: association.name.clone(),
            collaboration_id: record.id.clone(),
            collaboration_arn: record.arn.clone(),
            // `Schema$description` is required while
            // `ConfiguredTableAssociation$description` is not, so an association created
            // without one contributes a relation with an empty description.
            description: association.description.clone().unwrap_or_default(),
            create_time: association.create_time,
            update_time: association.update_time,
            r#type: SCHEMA_TYPE_TABLE.to_string(),
            schema_status_details: self.schema_status_details(table),
            resource_arn: Some(schema_resource_arn(
                region,
                &association.membership_id,
                &association.id,
            )),
            schema_type_properties: Some(SchemaTypeProperties::configuredTableAssociation(
                ConfiguredTableAssociationSchemaTypeProperties {
                    configured_table_association_id: association.id.clone(),
                },
            )),
        }
    }

    /// The modelled `SchemaSummary` for the relation `association` contributes to `record`:
    /// the relation's own schema, reported without the members a listing does not carry.
    ///
    /// Every member is read off [`Self::schema_view`] rather than resolved a second time, so
    /// a relation cannot report one value through a listing and another through a read. A
    /// summary carries no columns, so the dataset behind the configured table is not reached
    /// for it — the column types that projection takes are what a listing leaves unread.
    pub fn schema_summary_view(
        &self,
        record: &CollaborationRecord,
        association: &ConfiguredTableAssociation,
        region: &str,
    ) -> SchemaSummary {
        let schema = self.schema_view(record, association, region, &HashMap::new());
        SchemaSummary {
            name: schema.name,
            r#type: schema.r#type,
            creator_account_id: schema.creator_account_id,
            create_time: schema.create_time,
            update_time: schema.update_time,
            collaboration_id: schema.collaboration_id,
            collaboration_arn: schema.collaboration_arn,
            analysis_rule_types: schema.analysis_rule_types,
            analysis_method: schema.analysis_method,
            resource_arn: schema.resource_arn,
            selected_analysis_methods: schema.selected_analysis_methods,
        }
    }

    /// The `schemaStatusDetails` a relation reports: one entry per analysis rule type the
    /// configured table holds a rule for, and one bare entry for a table holding none.
    ///
    /// "A status of READY means that based on the SCHEMA ANALYSIS RULE, queries of the
    /// given analysis rule type are properly configured to run queries on this schema"
    /// (model shape `SchemaStatusDetail`), and the schema analysis rule of a relation an
    /// association contributes is the rule the underlying CONFIGURED TABLE holds — the one
    /// `GetSchemaAnalysisRule` serves. So a rule type is READY for the direct analysis of
    /// the relation as soon as the data provider has configured that rule on the table
    /// behind it and the relation is in the collaboration, which it is because the
    /// association that contributes it exists; a table holding no analysis rule at all is
    /// the one thing that leaves nothing configured to analyse, which is the
    /// ANALYSIS_RULE_MISSING reason.
    ///
    /// The analysis rule the ASSOCIATION itself holds governs the ADDITIONAL analyses and
    /// the result receivers its policy names, not the direct analysis of the relation, so
    /// it is not what makes this entry ready.
    fn schema_status_details(&self, table: Option<&ConfiguredTable>) -> Vec<SchemaStatusDetail> {
        let held: &[String] = table
            .map(|table| table.analysis_rule_types.as_slice())
            .unwrap_or_default();
        if held.is_empty() {
            return vec![SchemaStatusDetail {
                status: SCHEMA_STATUS_NOT_READY.to_string(),
                reasons: Some(vec![SchemaStatusReason {
                    code: SCHEMA_STATUS_REASON_ANALYSIS_RULE_MISSING.to_string(),
                    message: SCHEMA_ANALYSIS_RULE_MISSING_MESSAGE.to_string(),
                }]),
                // No rule type has been evaluated, because the table holds none.
                analysis_rule_type: None,
                configurations: None,
                analysis_type: ANALYSIS_TYPE_DIRECT_ANALYSIS.to_string(),
            }];
        }
        held.iter()
            .map(|analysis_rule_type| SchemaStatusDetail {
                status: SCHEMA_STATUS_READY.to_string(),
                // A ready relation has nothing to explain: `reasons` are "the reasons why
                // the schema status is set to its current state".
                reasons: None,
                analysis_rule_type: Some(analysis_rule_type.clone()),
                configurations: self.schema_configurations(table, analysis_rule_type),
                analysis_type: ANALYSIS_TYPE_DIRECT_ANALYSIS.to_string(),
            })
            .collect()
    }

    /// "The configuration details of the schema analysis rule for the given type"
    /// (`SchemaStatusDetail$configurations`): the configurations the STORED policy of that
    /// rule type declares, which is differential privacy where the policy configures it.
    fn schema_configurations(
        &self,
        table: Option<&ConfiguredTable>,
        analysis_rule_type: &str,
    ) -> Option<Vec<String>> {
        let rule = self.configured_table_analysis_rule(&table?.id, analysis_rule_type)?;
        let ConfiguredTableAnalysisRulePolicy::V1(policy) = &rule.policy;
        // Of the three policy members, only the custom rule declares a differential
        // privacy configuration (`AnalysisRuleCustom$differentialPrivacy`).
        let ConfiguredTableAnalysisRulePolicyV1::Custom(custom) = policy else {
            return None;
        };
        custom
            .differential_privacy
            .as_ref()
            .map(|_| vec![SCHEMA_CONFIGURATION_DIFFERENTIAL_PRIVACY.to_string()])
    }
}

/// `arn:aws:cleanrooms:<region>:<account>:membership/<membership id>/configuredtableassociation/<association id>`,
/// the form the model's `SchemaResourceArn` pattern declares.
///
/// It is the same layout the association's own ARN carries, so it is rendered by the one
/// renderer ([`super::configured_table_association_arn`]) rather than spelled out twice.
pub fn schema_resource_arn(region: &str, membership_id: &str, association_id: &str) -> String {
    super::configured_table_association_arn(region, membership_id, association_id)
}

/// The columns a relation reports: one per column the configured table allows "within
/// collaborations" (`ConfiguredTable$allowedColumns`), in the order that table declares
/// them, each with the type the dataset behind that table declares for it.
///
/// `column_types` is that dataset's declaration, keyed by the column name folded to
/// lowercase ([`super::underlying_column_types`]): it is resolved where the dataset's
/// schema lives, which is outside this store, so it is handed in rather than read here.
/// A column it says nothing about reports [`UNDECLARED_COLUMN_TYPE`].
fn schema_columns(
    table: Option<&ConfiguredTable>,
    column_types: &HashMap<String, String>,
) -> Vec<Column> {
    let Some(table) = table else {
        return Vec::new();
    };
    table
        .allowed_columns
        .iter()
        .map(|name| Column {
            name: name.clone(),
            r#type: column_types
                .get(&name.to_ascii_lowercase())
                .cloned()
                .unwrap_or_else(|| UNDECLARED_COLUMN_TYPE.to_string()),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use crate::state::test_emulator::{at, Emulator};

    /// The Data Catalog database the table below lives in.
    const DATABASE: &str = "schema_types_db";

    /// The catalog table the relation is contributed from, and the type it declares for each
    /// of its columns: one per form the column-type rule generalises over — a non-string
    /// physical type, a string one, a fractional one, a column the catalog declares NO type
    /// for, and a column spelled in mixed case, so the allowed list may name it in another.
    const TABLE: &str = "typed_purchases";
    const COLUMNS: [(&str, Option<&str>); 4] = [
        ("customer_id", Some("bigint")),
        ("Segment", Some("string")),
        ("amount", Some("double")),
        ("note", None),
    ];

    /// The partition key that table declares: "the partition keys for the dataset underlying
    /// this schema" are columns of the dataset too.
    const PARTITION_KEY: &str = "event_day";

    /// The alias the relation reaches the collaboration under: "the schema relation is
    /// referred to by this name when queried by a protected query".
    const ALIAS: &str = "typed_relation";

    /// Register [`TABLE`] in the Data Catalog, through Glue's own writes.
    async fn given_catalog_table(emulator: &Emulator) {
        let (status, answered) = emulator
            .glue(
                "CreateDatabase",
                json!({ "DatabaseInput": { "Name": DATABASE } }),
            )
            .await;
        assert_eq!(status, 200, "setup: CreateDatabase answered {answered}");

        let columns: Vec<Value> = COLUMNS
            .iter()
            .map(|(name, column_type)| match column_type {
                Some(column_type) => json!({ "Name": name, "Type": column_type }),
                None => json!({ "Name": name }),
            })
            .collect();
        let (status, answered) = emulator
            .glue(
                "CreateTable",
                json!({
                    "DatabaseName": DATABASE,
                    "TableInput": {
                        "Name": TABLE,
                        "TableType": "EXTERNAL_TABLE",
                        "StorageDescriptor": { "Columns": columns },
                        "PartitionKeys": [{ "Name": PARTITION_KEY, "Type": "string" }],
                    },
                }),
            )
            .await;
        assert_eq!(status, 200, "setup: CreateTable answered {answered}");
    }

    /// RULE: the relation a collaboration holds reports each of its columns with the TYPE the
    /// dataset behind its configured table declares for that column (and
    /// [`UNDECLARED_COLUMN_TYPE`] for a column that dataset declares no type for), and a
    /// relation's analysis rule type is READY for the DIRECT analysis of that relation once
    /// the schema analysis rule of that type is configured on the configured table behind it
    /// — before that, the relation is NOT_READY for the one reason that applies, its table
    /// holding no analysis rule at all.
    ///
    /// The columns span what the type rule generalises over: an integer type, a string type,
    /// a fractional type, a column the catalog declares no type for, a partition key, and a
    /// column the allowed list spells in another case than the catalog does. The Data Catalog
    /// entry is registered through Glue's own writes, so the types the relation reports are
    /// the ones that service holds.
    #[tokio::test]
    async fn a_relation_reports_the_catalog_type_of_each_column_and_its_rule_readiness() {
        let emulator = Emulator::new();
        given_catalog_table(&emulator).await;

        let (status, collaboration) = emulator
            .cleanrooms(
                "POST",
                "/collaborations",
                Some(json!({
                    "name": "typed-schema-collab",
                    "creatorDisplayName": "schema-owner",
                    "creatorMemberAbilities": ["CAN_QUERY", "CAN_RECEIVE_RESULTS"],
                    "members": [],
                    "queryLogStatus": "DISABLED",
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup: CreateCollaboration answered {collaboration}"
        );
        let collaboration_id = at(&collaboration, "/collaboration/id").to_string();

        let (status, membership) = emulator
            .cleanrooms(
                "POST",
                "/memberships",
                Some(json!({
                    "collaborationIdentifier": collaboration_id,
                    "queryLogStatus": "DISABLED",
                })),
            )
            .await;
        assert_eq!(status, 200, "setup: CreateMembership answered {membership}");
        let membership_id = at(&membership, "/membership/id").to_string();

        // The allowed list names every column the catalog table holds, with the mixed-case
        // one spelled in lower case: a column name is matched without regard to case, so this
        // names the same column.
        let allowed = ["customer_id", "segment", "amount", "note", PARTITION_KEY];
        let (status, configured) = emulator
            .cleanrooms(
                "POST",
                "/configuredTables",
                Some(json!({
                    "name": "typed_table",
                    "tableReference": {
                        "glue": { "tableName": TABLE, "databaseName": DATABASE }
                    },
                    "allowedColumns": allowed,
                    "analysisMethod": "DIRECT_QUERY",
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup: CreateConfiguredTable answered {configured}"
        );
        let table_id = at(&configured, "/configuredTable/id").to_string();

        let (status, association) = emulator
            .cleanrooms(
                "POST",
                &format!("/memberships/{membership_id}/configuredTableAssociations"),
                Some(json!({
                    "name": ALIAS,
                    "configuredTableIdentifier": table_id,
                    "roleArn": format!(
                        "arn:aws:iam::{}:role/clean-rooms-schema",
                        ::engine::emulator_account_id()
                    ),
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup: CreateConfiguredTableAssociation answered {association}"
        );

        // Each column carries the type the catalog declares for it, in the order the
        // configured table allows them.
        let expected_columns = json!([
            { "name": "customer_id", "type": "bigint" },
            { "name": "segment", "type": "string" },
            { "name": "amount", "type": "double" },
            { "name": "note", "type": super::UNDECLARED_COLUMN_TYPE },
            { "name": PARTITION_KEY, "type": "string" },
        ]);
        let read_schema = async || -> Value {
            let (status, read) = emulator
                .cleanrooms(
                    "GET",
                    &format!("/collaborations/{collaboration_id}/schemas/{ALIAS}"),
                    None,
                )
                .await;
            assert_eq!(status, 200, "expected GetSchema 200, got {status} with {read}");
            read["schema"].clone()
        };

        let schema = read_schema().await;
        assert_eq!(
            schema["columns"], expected_columns,
            "case {:?}: expected the catalog's column types, got {schema}",
            "before the table's analysis rule"
        );

        // The data provider has configured no analysis rule on the table behind the relation
        // yet, so nothing is configured to analyse on it.
        let detail = schema["schemaStatusDetails"][0].clone();
        assert_eq!(
            detail["status"].as_str(),
            Some(super::SCHEMA_STATUS_NOT_READY),
            "case {:?}: a table with no analysis rule is not ready, got {schema}",
            "before the table's analysis rule"
        );
        assert_eq!(
            detail["reasons"][0]["code"].as_str(),
            Some(super::SCHEMA_STATUS_REASON_ANALYSIS_RULE_MISSING),
            "case {:?}: expected the missing-rule reason, got {schema}",
            "before the table's analysis rule"
        );

        // Once that rule exists, the relation is READY for the direct analysis of that rule
        // type, and states no reason.
        let (status, rule) = emulator
            .cleanrooms(
                "POST",
                &format!("/configuredTables/{table_id}/analysisRule"),
                Some(json!({
                    "analysisRuleType": "LIST",
                    "analysisRulePolicy": {
                        "v1": {
                            "list": {
                                "joinColumns": ["customer_id"],
                                "listColumns": ["segment"],
                            }
                        }
                    },
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup: CreateConfiguredTableAnalysisRule answered {rule}"
        );

        let schema = read_schema().await;
        let detail = schema["schemaStatusDetails"][0].clone();
        for (member, expected) in [
            ("status", super::SCHEMA_STATUS_READY),
            ("analysisRuleType", "LIST"),
            ("analysisType", super::ANALYSIS_TYPE_DIRECT_ANALYSIS),
        ] {
            assert_eq!(
                detail[member].as_str(),
                Some(expected),
                "case {:?}: expected {member} {expected:?}, got {schema}",
                "after the table's analysis rule"
            );
        }
        assert_eq!(
            detail["reasons"],
            Value::Null,
            "case {:?}: a ready relation states no reason, got {schema}",
            "after the table's analysis rule"
        );
        // And the rule changed nothing about the columns the relation reports.
        assert_eq!(
            schema["columns"], expected_columns,
            "case {:?}: expected the catalog's column types, got {schema}",
            "after the table's analysis rule"
        );
    }
}
