// SPDX-License-Identifier: CC0-1.0

//! The module flow a link runs, and the one application of a change to it.
//!
//! `UpdateLinkModuleFlow` addresses a link through the gateway it is on, which is
//! how every link this store holds is addressed, whichever kind of link it is
//! ([`Addressed`](super::addressed_link::Addressed) resolves it and states the
//! rules every change to a link follows). The flow of modules each of them runs
//! follows those rules: the modules the call states are the WHOLE flow, a link
//! that has stopped where nothing moves it from has no flow left to configure,
//! and the link runs its prior flow until the change commits — which happens as
//! the link reaches service, since a flow runs exactly when the link carrying it
//! does. So both the pair of fields and the application live here once, and no
//! kind of link can drift from another about what its module flow is. The sibling
//! flow-configuration write holds its own change the same way
//! ([`Flows`](super::Flows)).

use std::time::SystemTime;

use crate::ops::types::ModuleConfiguration;

use super::{flow_modules_within_quota, ComAmazonawsRtbfabricRtbfabricState};

/// The module flow in service on one link, and the flow awaiting it.
#[derive(Debug, Clone, Default)]
pub struct ModuleFlow {
    /// The modules the link runs, in the order the call that configured it stated
    /// them; empty until a change puts one in service.
    in_service: Vec<ModuleConfiguration>,
    /// The flow the link has taken and not yet put in service; `None` when none
    /// is awaiting it. `Some(Vec::new())` is a flow of no modules, a change of
    /// its own: it is what clears the flow in service.
    pending: Option<Vec<ModuleConfiguration>>,
}

impl ModuleFlow {
    /// The flow in service, as every link reader reports `flowModules`.
    pub fn flow_modules(&self) -> Vec<ModuleConfiguration> {
        self.in_service.clone()
    }

    /// The flow awaiting the link, as every link reader reports
    /// `pendingFlowModules`: the modules awaiting the link, and no module at all
    /// when nothing is awaiting it.
    pub fn pending_flow_modules(&self) -> Vec<ModuleConfiguration> {
        self.pending.clone().unwrap_or_default()
    }

    /// Whether the link RUNS modules this surface put in service, which is what
    /// makes its flow configuration unreportable: a flow of modules configured
    /// here is not a configuration the flow-configuration member can carry, so a
    /// reader reports nothing there ([`Flows::reported`](super::Flows::reported)).
    /// A flow this surface has taken and not yet put in service is not what the
    /// link runs, and a flow of no modules leaves the link running none.
    pub fn runs_modules(&self) -> bool {
        !self.in_service.is_empty()
    }

    /// The flow the link has taken and not yet put in service, as the record
    /// holds it: `None` when nothing is awaiting the link, which is what tells a
    /// flow of no modules apart from no change at all.
    pub fn pending(&self) -> Option<&[ModuleConfiguration]> {
        self.pending.as_deref()
    }

    /// Take `modules` as the flow awaiting the link, which is what an accepted
    /// change leaves behind it.
    pub fn accept(&mut self, modules: Vec<ModuleConfiguration>) {
        self.pending = Some(modules);
    }

    /// Put the flow awaiting the link in service, if one is: the change commits
    /// as the link reaches service.
    pub fn commit(&mut self) {
        if let Some(taken) = self.pending.take() {
            self.in_service = taken;
        }
    }
}

/// What an accepted module-flow change leaves to report.
#[derive(Debug, Clone)]
pub struct ModuleFlowAccepted {
    /// The link the change was accepted on.
    pub link_id: String,
    /// The status the link now stands in: `PENDING_UPDATE` for a link that was
    /// carrying traffic, since the change applies while it keeps running its
    /// prior flow, and otherwise the status the link's own lifecycle owes it.
    pub status: String,
}

/// Why a module-flow change was not accepted.
#[derive(Debug, Clone)]
pub enum ModuleFlowRefused {
    /// The addressed gateway holds no link of that id, of any kind.
    NotFound,
    /// The link has stopped where nothing moves it from, so it has no flow left
    /// to configure: carries the words the refusal states.
    Terminal(String),
    /// The flow states more modules than one link may hold: carries the words the
    /// refusal states, as this store's one application of that bound words them
    /// ([`flow_modules_within_quota`](super::flow_modules_within_quota)).
    Quota(String),
}

impl ComAmazonawsRtbfabricRtbfabricState {
    /// Accept the module flow `modules` on the link `link_id` addressed through
    /// the gateway `gateway_id`, whichever kind of link that is.
    ///
    /// Nothing is written unless the change is accepted: a gateway holding no
    /// link of that id, a link that has stopped where nothing moves it from, and
    /// a flow past the modules one link may hold are each refused before anything
    /// is written, in that order — the link has to exist to have a status, and
    /// its status decides whether it has a flow to configure at all.
    pub fn accept_link_module_flow(
        &mut self,
        gateway_id: &str,
        link_id: &str,
        modules: Vec<ModuleConfiguration>,
        now: SystemTime,
    ) -> Result<ModuleFlowAccepted, ModuleFlowRefused> {
        let mut addressed = self
            .addressed_link(gateway_id, link_id)
            .ok_or(ModuleFlowRefused::NotFound)?;
        addressed
            .refuse_if_terminal(gateway_id)
            .map_err(ModuleFlowRefused::Terminal)?;
        // This store's own bound on one link's flow, measured on the flow the call
        // states and BEFORE it is stored, so the store never holds more than this
        // many modules for a link. It is applied through the store's ONE statement
        // of that bound, which the sibling flow-configuration write is held to as
        // well: what one link may hold is a property of the link, not of the
        // operation that fills it, so neither the comparison nor the words can
        // drift between them.
        flow_modules_within_quota(modules.len()).map_err(ModuleFlowRefused::Quota)?;

        // `modules` is required and states the WHOLE flow, so what it carries
        // replaces whatever flow the link had taken — the empty list included,
        // which is the flow of no modules. It is held as the flow awaiting the
        // link and put in service when the link is, so a reader sees the flow
        // actually running beside the one coming.
        addressed.module_flow.accept(modules);
        let link_id = addressed.link_id.to_string();
        let status = addressed.accepted(now);
        Ok(ModuleFlowAccepted { link_id, status })
    }
}

#[cfg(test)]
mod tests {
    use super::ModuleFlow;
    use crate::ops::types::ModuleConfiguration;

    /// A module named `name`, with the one required member a module needs
    /// (`smithy_query(query="shape", shape="ModuleConfiguration")`).
    fn module(name: &str) -> ModuleConfiguration {
        ModuleConfiguration {
            name: name.to_string(),
            ..ModuleConfiguration::default()
        }
    }

    /// The names of the modules a flow holds, in the order it holds them.
    fn names(modules: &[ModuleConfiguration]) -> Vec<String> {
        modules.iter().map(|module| module.name.clone()).collect()
    }

    /// A flow the link has taken is not in service until it commits, and what
    /// commits is the whole flow the change stated — the empty one included.
    #[test]
    fn a_flow_is_run_only_once_it_commits() {
        for (case, accepted, expected) in [
            ("one module", vec![module("Ingest")], vec!["Ingest".to_string()]),
            (
                "several modules, in the order stated",
                vec![module("Filter"), module("Ingest")],
                vec!["Filter".to_string(), "Ingest".to_string()],
            ),
            ("no module at all", Vec::new(), Vec::new()),
        ] {
            let mut flow = ModuleFlow::default();
            assert!(
                flow.pending().is_none(),
                "case {case:?}: expected a link with no accepted change to have no flow awaiting it"
            );
            flow.accept(vec![module("InService")]);
            flow.commit();
            assert_eq!(
                names(&flow.flow_modules()),
                vec!["InService".to_string()],
                "case {case:?}: expected the committed flow to be the one in service"
            );

            flow.accept(accepted.clone());
            assert_eq!(
                flow.pending().map(names),
                Some(names(&accepted)),
                "case {case:?}: expected the accepted flow to await the link"
            );
            assert_eq!(
                names(&flow.flow_modules()),
                vec!["InService".to_string()],
                "case {case:?}: expected the link to run its prior flow until the change commits"
            );
            flow.commit();
            assert_eq!(
                names(&flow.flow_modules()),
                expected,
                "case {case:?}: expected the change to be in service once it committed"
            );
            assert!(
                flow.pending().is_none(),
                "case {case:?}: expected nothing to await the link once the change committed"
            );
            assert!(
                flow.pending_flow_modules().is_empty(),
                "case {case:?}: expected a reader to report no flow awaiting the link, got {:?}",
                names(&flow.pending_flow_modules())
            );
        }
    }
}
