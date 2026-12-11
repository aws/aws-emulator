// SPDX-License-Identifier: CC0-1.0

//! The flow configuration a link runs, and the one it has taken and not yet put
//! in service.
//!
//! A link of any kind this store holds carries flows under the same rule:
//! `PutLinkFlows` replaces the whole configuration, the change applies
//! asynchronously, and the link serves its PRIOR flows until the change commits —
//! which happens as the link reaches service, since a flow runs exactly when the
//! link carrying it does. So the pair of fields and the commit live here once
//! rather than once per kind of link, and a link between two gateways cannot drift
//! apart from a link with one end outside the fabric about what its flows are.

use crate::ops::types::Flow;

use super::ModuleFlow;

/// The flows in service on one link, and the configuration awaiting it.
#[derive(Debug, Clone, Default)]
pub struct Flows {
    /// The flows the link serves, empty until a change puts one in service.
    in_service: Vec<Flow>,
    /// The flow configuration the link has taken and not yet put in service;
    /// `None` when none is awaiting it. `Some(Vec::new())` is a configuration of
    /// no flows, a change of its own: it is what removes every flow.
    pending: Option<Vec<Flow>>,
}

impl Flows {
    /// The flows a reader reports for a link whose module flow is `module_flow`.
    ///
    /// The member reports the flows the link SERVES, so a configuration it has
    /// taken and not yet put in service is not reported until it commits. It also
    /// distinguishes the two ways a link can serve no flows: a link that runs NO
    /// modules reports the EMPTY configuration — a link nothing has configured
    /// and a link whose configuration removed every flow both run none — while a
    /// link running modules the module-flow surface put in service reports
    /// nothing at all, since such a flow of modules is not a configuration this
    /// member can carry. So the member is absent exactly when the link runs
    /// modules that surface configured, and is otherwise the configuration in
    /// service, empty included.
    pub fn reported(&self, module_flow: &ModuleFlow) -> Option<Vec<Flow>> {
        (!module_flow.runs_modules()).then(|| self.in_service.clone())
    }

    /// Take `flows` as the configuration awaiting the link, which is what an
    /// accepted change leaves behind it.
    pub fn accept(&mut self, flows: Vec<Flow>) {
        self.pending = Some(flows);
    }

    /// Put the configuration awaiting the link in service, if one is: the change
    /// commits as the link reaches service.
    pub fn commit(&mut self) {
        if let Some(taken) = self.pending.take() {
            self.in_service = taken;
        }
    }

    /// Whether a change the link has taken is still awaiting it.
    pub fn change_pending(&self) -> bool {
        self.pending.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::{Flows, ModuleFlow};
    use crate::ops::types::{Flow, FlowModule, FlowPipeline, ModuleConfiguration, SequentialPipeline};

    /// A flow named `name`, with the one pipeline shape a flow needs to exist.
    fn flow(name: &str) -> Flow {
        Flow {
            name: name.to_string(),
            pipeline: FlowPipeline::Sequential(SequentialPipeline {
                modules: vec![FlowModule {
                    name: "Observe".to_string(),
                    module_version_arn: "arn:aws:rtbfabric:us-east-1::modules/module-observe/versions/2.0.0"
                        .to_string(),
                    ..FlowModule::default()
                }],
            }),
        }
    }

    /// A module of a link's module flow, with the one required member a module
    /// configuration needs (`smithy_query(query="shape",
    /// shape="ModuleConfiguration")`).
    fn module(name: &str) -> ModuleConfiguration {
        ModuleConfiguration {
            name: name.to_string(),
            ..ModuleConfiguration::default()
        }
    }

    /// The names of the flows a reader reports for a link running no modules.
    fn reported(flows: &Flows) -> Vec<String> {
        flows
            .reported(&ModuleFlow::default())
            .unwrap_or_default()
            .iter()
            .map(|flow| flow.name.clone())
            .collect()
    }

    /// An accepted change is not in service until it commits, and what commits is
    /// the whole configuration the change stated — the empty one included.
    #[test]
    fn a_change_is_served_only_once_it_commits() {
        for (case, accepted, expected) in [
            ("one flow", vec![flow("First")], vec!["First".to_string()]),
            ("another flow", vec![flow("Second")], vec!["Second".to_string()]),
            ("no flow at all", Vec::new(), Vec::new()),
        ] {
            let mut flows = Flows::default();
            assert!(
                !flows.change_pending(),
                "case {case:?}: expected a link with no accepted change to have none awaiting it"
            );
            flows.accept(vec![flow("InService")]);
            flows.commit();
            assert_eq!(
                reported(&flows),
                vec!["InService".to_string()],
                "case {case:?}: expected the committed configuration to be the one served"
            );

            flows.accept(accepted);
            assert!(
                flows.change_pending(),
                "case {case:?}: expected the accepted change to be awaiting the link"
            );
            assert_eq!(
                reported(&flows),
                vec!["InService".to_string()],
                "case {case:?}: expected the link to serve its prior flows until the change commits"
            );
            flows.commit();
            assert_eq!(
                reported(&flows),
                expected,
                "case {case:?}: expected the change to be in service once it committed"
            );
            assert!(
                !flows.change_pending(),
                "case {case:?}: expected nothing to be awaiting the link once the change committed"
            );
        }
    }

    /// What a reader reports for the flows member: the EMPTY configuration for a
    /// link that runs no modules at all — a link nothing has configured and a
    /// link whose configuration removed every flow both run none — and nothing at
    /// all for a link running modules the module-flow surface put in service,
    /// which is the one distinction the member makes. What either surface has
    /// taken and not yet put in service decides neither, since the member reports
    /// the flows the link SERVES.
    #[test]
    fn a_link_with_no_modules_is_reported_apart_from_one_with_a_module_flow() {
        /// One row: the case, the configuration put in service (`None` for a link
        /// nothing has configured), what the module flow has been through, and
        /// the flow names a reader reports — `None` where it reports no member at
        /// all.
        type Case = (
            &'static str,
            Option<Vec<Flow>>,
            fn(&mut ModuleFlow),
            Option<Vec<String>>,
        );

        let untouched: fn(&mut ModuleFlow) = |_| {};
        let in_service: fn(&mut ModuleFlow) = |flow| {
            flow.accept(vec![module("Ingest")]);
            flow.commit();
        };
        let awaiting: fn(&mut ModuleFlow) = |flow| flow.accept(vec![module("Ingest")]);
        let cleared: fn(&mut ModuleFlow) = |flow| {
            flow.accept(vec![module("Ingest")]);
            flow.commit();
            flow.accept(Vec::new());
            flow.commit();
        };

        let cases: Vec<Case> = vec![
            (
                "a link nothing has configured",
                None,
                untouched,
                Some(Vec::new()),
            ),
            (
                "a configuration in service",
                Some(vec![flow("Main")]),
                untouched,
                Some(vec!["Main".to_string()]),
            ),
            (
                "every flow removed by the empty configuration",
                Some(Vec::new()),
                untouched,
                Some(Vec::new()),
            ),
            (
                "modules the module-flow surface put in service",
                None,
                in_service,
                None,
            ),
            (
                "a configuration in service and modules from the module-flow surface",
                Some(vec![flow("Main")]),
                in_service,
                None,
            ),
            (
                "modules the module-flow surface has taken and not put in service",
                Some(vec![flow("Main")]),
                awaiting,
                Some(vec!["Main".to_string()]),
            ),
            (
                "the module flow cleared again",
                Some(vec![flow("Main")]),
                cleared,
                Some(vec!["Main".to_string()]),
            ),
            (
                "neither a module nor a flow left",
                Some(Vec::new()),
                cleared,
                Some(Vec::new()),
            ),
        ];

        for (case, configuration, configure_modules, expected) in cases {
            let mut flows = Flows::default();
            if let Some(configuration) = configuration {
                flows.accept(configuration);
                flows.commit();
            }
            let mut module_flow = ModuleFlow::default();
            configure_modules(&mut module_flow);

            let names = flows.reported(&module_flow).map(|reported| {
                reported
                    .iter()
                    .map(|flow| flow.name.clone())
                    .collect::<Vec<_>>()
            });
            assert_eq!(
                names, expected,
                "case {case:?}: expected the reported flows {expected:?}, got {names:?}"
            );
        }
    }
}
