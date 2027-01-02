// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty, and now its harness with it — the way the empty
//! suite files beside it are (`aoss_ingestion_counts_each_source_object_encoding`,
//! `opensearch_ingestion_from_amazon_s3`): `automod` declares it as a module of this target
//! with nothing in it.
//!
//! What it drove — what an OpenSearch Serverless INGESTION takes in from its Amazon S3 source
//! and indexes into the collection's own index — needed only services the OWNING crate's own
//! test target links, so it moved to
//! `services/service-com-amazonaws-opensearchserverless-opensearchserverless/tests/all/\
//! ingestion_from_amazon_s3.rs` and `ingestion_counts_each_source_object_encoding.rs` — so
//! nothing calls these helpers any longer, and a helper nothing calls is dead code this target
//! refuses to compile.
//!
//! The assembled router, the Amazon S3 and Amazon SQS wires and the two JSON readers stayed
//! behind for the one suite beside it that drove them,
//! `opensearch_ingestion_from_amazon_s3`, which has since been relocated the same way (to
//! `services/service-com-amazonaws-opensearch-amazonopensearchservice/tests/all/\
//! ingestion_from_amazon_s3.rs`); with its last caller gone, a harness nothing drives is dead
//! code this crate's test target is compiled with denied, so it goes too. Nothing it asserted
//! is unasserted: every row lives in the owning crates' own suites.
//!
//! The file is left without items; the next change able to delete a path should delete it.
