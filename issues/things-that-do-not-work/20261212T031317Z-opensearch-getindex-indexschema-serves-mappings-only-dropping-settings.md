Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-semantic-index-lifecycle
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-semantic-index-lifecycle
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-b1c33e57.aliases
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-b1c33e57.mappings.properties.title.semantic_enrichment.embedding_field
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-b1c33e57.mappings.properties.title.semantic_enrichment.language_option
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-b1c33e57.settings
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-b1c33e57.mappings.properties.summary.semantic_enrichment.embedding_field
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-b1c33e57.mappings.properties.summary.semantic_enrichment.language_option
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: b8e71fccaa30412f6c77c02ad9774573a9a732d4

# opensearch GetIndex IndexSchema serves mappings only, dropping settings, aliases and per-property semantic_enrichment

> _Note: this issue was identified against the code base at commit `b8e71fccaa30412f6c77c02ad9774573a9a732d4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIndex

## Description
One cause, seen in two replay clusters of the semantic-index lifecycle fixture (the index after one enriched property, and again after a second one).

AWS: Smithy: GetIndex GET /2021-01-01/opensearch/domain/{DomainName}/index/{IndexName}, code 200, output IndexSchema @required, a document shape. The document's content is recorded behavior only: AWS returns the index's full schema document keyed by index name, with the three blocks the engine keeps - 'aliases' (an empty object when the index has none), 'mappings' (whose properties carry, for a semantically enriched field, a semantic_enrichment block with embedding_field and language_option), and 'settings' (an 'index' object carrying number_of_shards, number_of_replicas, provided_name, creation_date, uuid, version.created, default_pipeline, search.default_pipeline and replication.type). The requirement is that document's structure and the values that came from the request or the index's own configuration (shard/replica counts, provided_name, the configured ingest/search pipelines, the enrichment's embedding_field and language_option); per-environment values inside it - the index uuid, the creation_date instant and the engine's version.created build number - are not.
Emulator: answers 200 but serves a mappings-only document: $.IndexSchema.<index>.settings is absent (None), $.IndexSchema.<index>.aliases is absent (expected {}), and every enriched property's semantic_enrichment.embedding_field / semantic_enrichment.language_option is absent from the mappings it does serve.
Why: GetIndex is the only way a client reads back what it created. With no settings block it cannot see the shard/replica layout or which ingest/search pipeline the index is wired to, with no aliases key it cannot tell 'no aliases' from 'not reported', and with no semantic_enrichment it cannot confirm that the semantic field it configured is enriched or which embedding field and language the enrichment uses - so a client that round-trips the schema (reads it to re-apply, diff or migrate it) silently drops the index's settings, pipelines and enrichment configuration.
Fix: the GetIndex handler's IndexSchema projection in the opensearch service crate, and the index state it reads - retain the settings and aliases blocks and the per-property enrichment alongside the mappings instead of projecting mappings only.
Traces: opensearch-semantic-index-lifecycle#task#4, opensearch-semantic-index-lifecycle#task#7.
Related, NOT a duplicate - none of these open issues owns the replay key of these two clusters, which still diverge: 20261209T151542Z-opensearch-getindex-drops-index-settings-aliases-and-semantic.md, 20261209T193139Z-opensearch-the-getindex-indexschema-projection-retains-no-settings.md, 20261210T075502Z-opensearch-getindex-indexschema-omits-the-settings-block-aliases.md, 20261210T224811Z-opensearch-getindex-still-serves-a-mappings-only-indexschema.md and 20261211T033115Z-opensearch-read-path-projections-drop-modeled-and-recorded.md. This is a re-replay of the same fault; a fixer closing any of them must re-replay these two steps as well.

## Evidence
opensearch-semantic-index-lifecycle#task#4 (GetIndex, 200 vs 200): $.IndexSchema.<index>.settings: missing (expected {'index': {'replication': {'type': 'DOCUMENT'}, 'search': {'default_pipeline': '<index>-search-pipeline'}, 'number_of_shards': '5', 'provided_name': '<index>', 'default_pipeline': '<index>-ingest-pipeline', 'creation_date': '<instant>', 'number_of_replicas': '1', 'uuid': '<uuid>', 'version': {'created': '<build>'}}}, got None); $.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.embedding_field: missing (expected 'title_embedding', got None); ...semantic_enrichment.language_option: missing (expected 'ENGLISH', got None); $.IndexSchema.<index>.aliases: missing (expected {}, got None).
opensearch-semantic-index-lifecycle#task#7 (same operation, after a second enriched property): the same four omissions plus $.IndexSchema.<index>.mappings.properties.summary.semantic_enrichment.embedding_field (expected 'summary_embedding') and .language_option (expected 'ENGLISH'), both None.

## Steps to Reproduce
Replay the wire corpus (replay_wire_corpus), fixture opensearch-semantic-index-lifecycle. Create a domain and an index with 5 shards / 1 replica, an ingest pipeline and a search pipeline, and a semantically enriched text property; then GET /2021-01-01/opensearch/domain/{DomainName}/index/{IndexName} (step task#4). The returned IndexSchema.<index> must carry an 'aliases' key ({} when none), a 'settings.index' block with number_of_shards, number_of_replicas, provided_name, default_pipeline, search.default_pipeline, replication.type, uuid, creation_date and version.created, and mappings.properties.<field>.semantic_enrichment with embedding_field and language_option. Add a second enriched property and repeat (step task#7): both properties' semantic_enrichment blocks must be present.
