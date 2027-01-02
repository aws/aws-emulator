// SPDX-License-Identifier: CC0-1.0

//! Which Certificate Manager certificates a CLASSIC load balancer presents, as the service
//! that HOLDS those certificates has to see it.
//!
//! A TLS-terminating listener serves a certificate this service does not own: the
//! certificate is Certificate Manager's resource, and that service reports the resources
//! using one (`CertificateDetail$InUseBy`) and protects it while any of them does. It cannot
//! see this store, so the fact has to be written where it can read it — the ONE shared
//! directory
//! (`::service_common::acm_certificate_associations::CertificateAssociationDirectory`),
//! which the engine keys by TYPE, so a copy of its own in this service's state would be
//! invisible to the reader. The accessor is the sibling model's
//! ([`elbv2::state::certificate_association_directory`]), for the reason this crate reads
//! EC2's network through that model too: one reader of one shared record rather than a
//! second downcast of the same engine.
//!
//! THE CONSUMER IS THE LOAD BALANCER, not the listener: a certificate is presented by the
//! endpoint that terminates the connection, and that endpoint is the load balancer, whose
//! ARN is the one a certificate's report names. So the set recorded against a load balancer
//! is the union of the `SSLCertificateId` of every listener it holds
//! ([`ComAmazonawsElasticloadbalancingElasticloadbalancingV7State::certificates_presented_in`]),
//! and one call rewrites that whole set ([`record_certificate_consumers`]), so a listener
//! created, swapped or deleted — and a load balancer deleted altogether — leaves exactly the
//! references the store still holds.
//!
//! Only Certificate Manager certificate ARNs are recorded. A listener may equally serve a
//! server certificate uploaded to IAM, which is a resource of that service and not of the
//! one this directory is read by.
//!
//! LOCK ORDER: the caller holds this service's own store and this module takes the directory
//! under it, never the other way round, so two services cannot invert the order between
//! them.

use std::time::{Duration, SystemTime};

use super::{elbv2, ComAmazonawsElasticloadbalancingElasticloadbalancingV7State as ElbState};

/// The ARN namespace of Elastic Load Balancing, which is the vendor field of a load
/// balancer's own ARN whichever model created it.
const SERVICE_NAMESPACE: &str = "elasticloadbalancing";

/// How long a certificate reference a load balancer has given up stays accounted for.
///
/// A reference is not free the instant a listener stops naming it: the endpoint that was
/// serving the certificate has to stop presenting it first, and this service accepts that
/// work rather than completing it inside the call. A CHOSEN span (AWS takes longer), long
/// enough that a caller acting straight after the call still sees the reference, short enough
/// that a caller waiting for the release does not wait on AWS's own timescale. The due
/// instant is stored in the directory; nothing ever sleeps for it.
pub const CERTIFICATE_RELEASE_SPAN: Duration = Duration::from_secs(3);

/// The ARN of the Classic load balancer `load_balancer_name` in `region` — the value a
/// certificate's report names it by.
///
/// Elastic Load Balancing writes a Classic load balancer's resource field as
/// `loadbalancer/<name>`, the name being unique within the account's load balancers for the
/// Region, so the ARN follows from the record's own region and name and is derived rather
/// than stored.
pub fn load_balancer_arn(region: &str, load_balancer_name: &str) -> String {
    ::emulator_server::emulator_arn(
        SERVICE_NAMESPACE,
        region,
        &format!("loadbalancer/{load_balancer_name}"),
    )
}

impl ElbState {
    /// Every Certificate Manager certificate the load balancer `load_balancer_name` of
    /// `region` presents right now: the `SSLCertificateId` of each of its listeners, as the
    /// store holds them.
    ///
    /// Derived from the listeners that EXIST rather than accumulated, so a listener that is
    /// gone contributes nothing and a load balancer this store no longer holds presents
    /// nothing at all.
    pub fn certificates_presented_in(
        &self,
        region: &str,
        load_balancer_name: &str,
    ) -> Vec<String> {
        let mut arns: Vec<String> = self
            .load_balancers_in(region)
            .and_then(|records| records.get(load_balancer_name))
            .into_iter()
            .flat_map(|record| record.listeners.iter())
            .filter_map(|listener| listener.ssl_certificate_id.clone())
            .filter(|arn| ::service_common::arn::ACM_CERTIFICATE.admits(arn))
            .collect();
        arns.sort();
        arns.dedup();
        arns
    }
}

/// Record in the shared directory exactly which certificates the load balancer
/// `load_balancer_name` of `region` presents, as `store` now holds it.
///
/// Called by every operation that changes which certificates a load balancer presents — a
/// listener created, given another certificate or deleted, or the whole load balancer
/// removed — with this service's own store already locked and holding the result of the
/// change. The directory entry is REPLACED, so a reference the store no longer holds cannot
/// survive the call, and a load balancer this store holds nothing for ends up presenting
/// nothing.
///
/// A reference the load balancer gives up stays accounted for for
/// [`CERTIFICATE_RELEASE_SPAN`]. Nothing sleeps for it.
pub fn record_certificate_consumers<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    store: &ElbState,
    region: &str,
    load_balancer_name: &str,
    now: SystemTime,
) {
    let Some(directory) = elbv2::state::certificate_association_directory(engine) else {
        // Answer by leaving the directory unwritten: the record is an aid to the service
        // that holds the certificate, never part of this operation's own answer, so an
        // engine carrying no directory still serves the call.
        return;
    };
    directory.lock().record_resource(
        &load_balancer_arn(region, load_balancer_name),
        store.certificates_presented_in(region, load_balancer_name),
        now,
        CERTIFICATE_RELEASE_SPAN,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ARN a certificate's report names a Classic load balancer by is the one Elastic
    /// Load Balancing publishes for it: this service's namespace, the record's own Region and
    /// `loadbalancer/<name>`.
    #[test]
    fn a_load_balancer_is_named_by_its_published_arn() {
        // The rows differ along the two fields the ARN is derived from.
        let rows: &[(&str, &str)] = &[
            ("us-east-1", "web"),
            ("eu-west-1", "web"),
            ("ap-southeast-2", "another-load-balancer"),
        ];
        for (region, name) in rows {
            let arn = load_balancer_arn(region, name);
            assert_eq!(
                arn,
                format!(
                    "arn:aws:{SERVICE_NAMESPACE}:{region}:{}:loadbalancer/{name}",
                    ::emulator_server::emulator_account_id()
                ),
                "case {region}/{name}: wrong load balancer ARN, got {arn}"
            );
        }
    }

    /// What a load balancer presents follows from the listeners the store holds: the
    /// Certificate Manager certificates among their `SSLCertificateId`s, once each, and
    /// nothing for a load balancer the store does not hold.
    #[test]
    fn only_the_certificate_manager_certificates_of_held_listeners_are_presented() {
        let region = "us-west-2";
        let acm_one =
            "arn:aws:acm:us-west-2:000000000000:certificate/11111111-1111-1111-1111-111111111111";
        let acm_two =
            "arn:aws:acm:us-west-2:000000000000:certificate/22222222-2222-2222-2222-222222222222";
        let uploaded = "arn:aws:iam::000000000000:server-certificate/uploaded";

        let mut store = ElbState::default();
        let mut record = crate::state::LoadBalancer {
            name: "presenter".to_string(),
            dns_name: String::new(),
            canonical_hosted_zone_name_id: String::new(),
            scheme: crate::state::SCHEME_INTERNET_FACING.to_string(),
            created_time: SystemTime::UNIX_EPOCH,
            listeners: Vec::new(),
            availability_zones: Vec::new(),
            subnets: Vec::new(),
            subnet_zones: ::std::collections::BTreeMap::new(),
            security_groups: Vec::new(),
            source_security_group: None,
            vpc_id: None,
            instances: crate::state::InstanceSet::default(),
            // No network of its own: this record is built to be read, not placed.
            network_interface_ids: Vec::new(),
            health_check: crate::state::HealthCheckConfig::default_for_instance_port(80),
            policies: ::std::collections::BTreeMap::new(),
            backend_server_policies: ::std::collections::BTreeMap::new(),
            attributes: crate::state::AttributeConfig::default(),
            tags: ::std::collections::BTreeMap::new(),
        };
        // One certificate on two listeners, a second on a third, a server certificate of
        // another service on a fourth, and a listener carrying none at all.
        for (port, certificate) in [
            (443, Some(acm_one)),
            (8443, Some(acm_one)),
            (9443, Some(acm_two)),
            (10443, Some(uploaded)),
            (80, None),
        ] {
            record.listeners.push(
                crate::state::listener_entry(
                    if certificate.is_some() { "HTTPS" } else { "HTTP" },
                    port,
                    None,
                    8080,
                    certificate,
                )
                .expect("a listener the model's own rules admit"),
            );
        }
        store
            .regions
            .entry(region.to_string())
            .or_default()
            .insert(record.name.clone(), record);

        assert_eq!(
            store.certificates_presented_in(region, "presenter"),
            vec![acm_one.to_string(), acm_two.to_string()],
            "case a load balancer with five listeners: expected each Certificate Manager \
             certificate once, got {:?}",
            store.certificates_presented_in(region, "presenter")
        );
        for (case, region, name) in [
            ("another region", "eu-west-1", "presenter"),
            ("another name", "us-west-2", "absent"),
        ] {
            assert!(
                store.certificates_presented_in(region, name).is_empty(),
                "case {case}: a load balancer the store does not hold presents nothing, got \
                 {:?}",
                store.certificates_presented_in(region, name)
            );
        }
    }
}
