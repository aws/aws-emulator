// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of ONE rule: the DNSSEC surface is UNSUPPORTED for a private hosted
//! zone, so every operation of it refuses such a zone with `InvalidArgument` instead of
//! reporting or changing DNSSEC state for it.
//!
//! DNSSEC signs the answers a zone publishes so a resolver can verify them against the chain
//! of trust that starts at the DNS root. A private hosted zone is "visible only in the VPCs
//! that you specify" (`HostedZoneConfig$PrivateZone`): it stands in no public parent and is
//! answered only inside its VPCs, so there is no chain for it to hang from and nothing to
//! sign it into. `GetDNSSEC`, `EnableHostedZoneDNSSEC`, `DisableHostedZoneDNSSEC` and
//! `CreateKeySigningKey` each model `InvalidArgument` (HTTP 400)
//! (`smithy_query(query="operation", operation="GetDNSSEC,EnableHostedZoneDNSSEC,\
//! DisableHostedZoneDNSSEC,CreateKeySigningKey")`), which is the refusal they answer.
//!
//! One private zone is one row of that class, so the table below spans it: zones differing
//! in label count, in the VPC they are visible in and in their position among the zones the
//! store holds, each read and written through every operation of the surface — and the
//! PUBLIC zone beside them, which is served.

use smithy_server_runtime::MultiServiceRouter;

use crate::dnssec_status::{disable_dnssec, enable_dnssec, get_dnssec};
use crate::hosted_zone_records::{create_zone_ok, router, Reply, FIXTURE_VPCS};
use crate::key_signing_keys::create_ksk;
use crate::vpc_associations::create_private_zone;

/// How Route 53 words the refusal. Fixed text: the refusal is about the KIND of zone, so
/// there is nothing of the request in it.
const REFUSAL: &str = "Operation is unsupported for private hosted zones.";

/// A customer managed key ARN for the `CreateKeySigningKey` rows. The refusal is answered
/// before any key is read, so what this names never has to resolve.
const KMS_ARN: &str = "arn:aws:kms:us-east-1:123456789012:key/11111111-2222-3333-4444-555555555555";

/// Every operation of the DNSSEC surface, called against one zone.
async fn dnssec_calls(router: &MultiServiceRouter, zone_id: &str) -> Vec<(&'static str, Reply)> {
    vec![
        ("GetDNSSEC", get_dnssec(router, zone_id).await),
        (
            "EnableHostedZoneDNSSEC",
            enable_dnssec(router, zone_id).await,
        ),
        (
            "DisableHostedZoneDNSSEC",
            disable_dnssec(router, zone_id).await,
        ),
        (
            "CreateKeySigningKey",
            create_ksk(router, zone_id, "ksk_for_private_zone", "ACTIVE", KMS_ARN).await,
        ),
    ]
}

#[tokio::test]
async fn every_dnssec_operation_refuses_a_private_hosted_zone() {
    // The rule: a zone answered only inside its VPCs can have no DNSSEC, so each operation
    // of the surface refuses it with the same sentence — rather than handing back a DNSSEC
    // status and key list for a zone that can never be signed.
    let router = router();
    let rows = [
        (
            "a two-label private zone",
            "internal.example",
            "private-dnssec-0",
            FIXTURE_VPCS[0].0,
        ),
        (
            "a four-label private zone in another VPC",
            "a.b.other-internal.example",
            "private-dnssec-1",
            FIXTURE_VPCS[4].0,
        ),
    ];
    for (case, name, caller_reference, vpc) in rows {
        let zone_id = create_private_zone(&router, name, caller_reference, vpc).await;
        for (operation, reply) in dnssec_calls(&router, &zone_id).await {
            assert_eq!(
                reply.status, 400,
                "case {case:?}: expected 400 from {operation}, got {} with body {}",
                reply.status, reply.body
            );
            assert_eq!(
                reply.error_code(),
                "InvalidArgument",
                "case {case:?}: expected error code InvalidArgument from {operation}, got {:?} \
                 with body {}",
                reply.error_code(),
                reply.body
            );
            let message = reply.first("Error/Message").unwrap_or_default();
            assert_eq!(
                message, REFUSAL,
                "case {case:?}: expected {operation} to answer {REFUSAL:?}, got {message:?}"
            );
        }
        // The refusal is a refusal, not a write: reading again reports the same refusal and
        // the zone was not signed on the way past.
        let again = get_dnssec(&router, &zone_id).await;
        assert_eq!(
            again.status, 400,
            "case {case:?}: reading again must report the same refusal, got {} with body {}",
            again.status, again.body
        );
    }
}

#[tokio::test]
async fn a_public_hosted_zone_is_still_served_its_dnssec_state() {
    // Where the rule stops: a public zone has a chain to hang from, so the same read is
    // served its own DNSSEC state rather than refused.
    let router = router();
    let zone_id = create_zone_ok(&router, "public.example.com", "public-dnssec").await;
    let reply = get_dnssec(&router, &zone_id).await;
    assert_eq!(
        reply.status, 200,
        "expected 200 from GetDNSSEC on a public zone, got {} with body {}",
        reply.status, reply.body
    );
    let message = reply.first("Error/Message").unwrap_or_default();
    assert_ne!(
        message, REFUSAL,
        "a public zone is not refused as a private one, got body {}",
        reply.body
    );
    assert!(
        reply.first("Status/ServeSignature").is_some(),
        "expected the read to report the zone's signing status, got body {}",
        reply.body
    );
}
