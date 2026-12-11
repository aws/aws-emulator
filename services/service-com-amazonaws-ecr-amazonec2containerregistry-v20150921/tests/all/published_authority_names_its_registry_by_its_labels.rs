// SPDX-License-Identifier: CC0-1.0

//! Retired: the premise this suite was written on — that `Repository$repositoryUri` NAMES the
//! registry holding the repository by labels carried INSIDE the value — is not this service's
//! rule. The member carries the layout AWS publishes it in, an authority, one `/` and then
//! exactly the repository's own name, with an ADDRESS this emulator answers that registry at in
//! place of AWS's own DNS name: a client that splits the value on the first `/` dials that
//! address and asks it for exactly the path that follows, so nothing may be written between the
//! two.
//!
//! Where this suite's cases live now:
//! `crate::published_repository_uri_is_an_address_and_a_name` drives the whole rule — the two
//! parts of the value, the registry recovered from the address, the identity members beside it
//! and a pull at the value — over several Regions, partitions and repository-name forms;
//! `crate::published_authority_resolves_to_the_registry_serving_it` keeps the recovery of the
//! holding registry from the address it is published at; `crate::repository_registry_uri` keeps
//! the identity (`Repository$registryId`, `Repository$repositoryArn`) reported beside the value;
//! and the registry host AWS publishes, which this emulator READS and SERVES but never
//! announces, is kept by `crate::registry_v2_pull` and `crate::pull_through_cache_import`.
