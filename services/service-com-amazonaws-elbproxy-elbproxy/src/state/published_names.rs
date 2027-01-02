// SPDX-License-Identifier: CC0-1.0

//! Why the name a proxy publishes is recorded in NO resolver register.
//!
//! The `dnsName` a proxy publishes is a name composed from the proxy's own identity over the zone
//! this emulator announces names in (`super::published_dns_name`). A name under the zone RFC 6761
//! reserves for the loopback interface is answered with that interface by every resolver — section
//! 6.3 reserves that zone's names, not only its single label — and a name under a zone an operator
//! serves this emulator under is that operator's to answer, so the composed name needs no register
//! of this emulator's own to lead a client back to this process.
//!
//! What a register of published names ([`::service_common::published_resource_names`]) answers is
//! the ADDRESSES of the nodes a resource holds, and this service provisions none: a proxy is a
//! control-plane record here, and no listener of this emulator accepts the traffic an Envoy proxy
//! would carry. Recording per-node addresses for it would claim nodes that do not exist, so
//! nothing is recorded, and the names no register covers are left to the resolver that asked.
//!
//! Intentionally code-free: the module holds the reading, beside the minting it is about.
