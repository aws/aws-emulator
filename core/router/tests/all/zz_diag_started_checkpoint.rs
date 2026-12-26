// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a `zz_diag_*` probe, kept because `automod` declares one
//! module per `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It drove an Auto Scaling instance refresh running under `CheckpointPercentages` against the
//! emulator a customer STARTS — the built binary on its own TLS port, every call signed as an
//! SDK signs it — and read the checkpoint announcement off the Amazon SQS target of a rule
//! matching it. The call shapes and the fixture it was driven by are husks themselves now
//! ([`crate::zz_diag_router_checkpoint`]), the last suite that drove calls through them having
//! been retired beside it.
//!
//! The rule it drove is the Auto Scaling service's own, and that crate's own target states and
//! spans it — the same thresholds, the same skipped checkpoint and the same `detail` members,
//! over the publication path and in process rather than over the started binary's wire
//! (`services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/tests/all/instance_refresh_checkpoint_events.rs`).
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release, and the gate refuses every
//! fix while it is over. The probes of this directory are where that reach is bought most
//! cheaply, and a probe driven through the heaviest harness in this target — the started binary,
//! signed call by signed call — is the most expensive of them. It asserts nothing, on purpose.
