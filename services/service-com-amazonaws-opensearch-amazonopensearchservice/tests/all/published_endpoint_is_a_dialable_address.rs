// SPDX-License-Identifier: CC0-1.0

//! Superseded before it landed: the rule this suite was written for — the member a client is
//! handed for a domain's data plane carries an address this emulator answers, not a name
//! nothing on the client's machine resolves — is pinned by
//! [`super::published_endpoint_is_reachable`] and
//! [`super::published_endpoint_is_a_dns_host_name`], which arrived on the mainline while this
//! branch was being written and state the same rule over the same access modes and readers.
//! Keeping a second copy of those cases would duplicate them, so this file carries none.
