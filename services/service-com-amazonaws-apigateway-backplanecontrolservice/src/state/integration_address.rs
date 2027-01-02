// SPDX-License-Identifier: CC0-1.0

//! WHICH identifier of a `.../methods/{httpMethod}/integration[/responses/{statusCode}]`
//! address a refusal names when the address resolves to nothing.
//!
//! A refusal names THE RECORD THE CALL ITSELF HAD TO FIND — the deepest record of the address
//! the call does not create for itself — so a caller reads off the sentence which record is
//! missing for the call it tried:
//!
//! * the resource above every method is resolved first and reported as the resource;
//! * a call whose own target IS the method (the method record, one of its method responses, a
//!   simulated invocation) and a call that WRITES the method's integration slot
//!   (`PutIntegration` attaches one, `DeleteIntegration` clears it) need the METHOD and not the
//!   integration, so a verb that names no method of the resource is reported as the method
//!   ([`NO_SUCH_METHOD`]);
//! * a call that needs the INTEGRATION to stand (its own read and patch, and every call on one
//!   of its integration responses) reports whichever of the two the ADDRESS left it unable to
//!   produce, and that turns on what the verb it carries can name. A method's integration is
//!   keyed by the HTTP method it serves, so an address spelled with an HTTP verb
//!   ([`crate::ops::put_method::names_an_http_verb`]) keys an integration whether or not a
//!   method stands under it, and the integration is the record such a call could not produce
//!   ([`NO_SUCH_INTEGRATION`]) — the method's slot being empty and the resource holding no
//!   method under that verb alike. A verb that is NOT an HTTP method — API Gateway's `ANY`
//!   catch-all, which names a resource's catch-all METHOD rather than a verb, or a spelling no
//!   method can be stored under — keys no integration by itself, so it reaches one only
//!   through the method record it names: where that method stands the integration is reported
//!   as before, and where none stands the identifier that resolved to nothing is the METHOD;
//! * and the `statusCode` half below the integration is reported as the status code once the
//!   integration stands.
//!
//! Shared by every call addressed at a method, at an integration or at one of its integration
//! responses, so each one resolves the chain the same way and states the same sentence for the
//! same unresolvable record.

use super::*;

/// The sentence an address below a method reports when NO method stands under the verb it
/// carries and the CALL needed the method's integration: which record such a call could not
/// produce is what the verb itself can name — see this module's header.
fn no_integration_under(http_method: &str) -> String {
    if crate::ops::put_method::names_an_http_verb(http_method) {
        NO_SUCH_INTEGRATION.to_string()
    } else {
        NO_SUCH_METHOD.to_string()
    }
}

impl ResourceEntry {
    /// The method stored under the verb the request spelled, however the caller's own call is
    /// refused when there is none.
    ///
    /// The ONE place this address's method half is resolved: a method's verb is an IDENTIFIER
    /// resolved exactly as the request spelled it ([`crate::ops::put_method::method_key`]), so
    /// a verb outside the catalog — or one of them in another letter case — names no method
    /// here, and the four public lookups below cannot drift on that.
    fn stored_method(&self, http_method: &str) -> Option<&MethodEntry> {
        self.methods
            .get(&crate::ops::put_method::method_key(http_method))
    }

    /// [`Self::stored_method`] for a call that writes what it finds.
    fn stored_method_mut(&mut self, http_method: &str) -> Option<&mut MethodEntry> {
        self.methods
            .get_mut(&crate::ops::put_method::method_key(http_method))
    }

    /// The method a `.../methods/{httpMethod}` address names on this resource, or the
    /// sentence that address is refused with.
    ///
    /// For a call that needs THE METHOD: its own target is the method record, one of that
    /// method's responses or a simulated invocation of it. A call that needs the method's
    /// INTEGRATION to stand resolves the same verb through
    /// [`Self::method_of_an_integration`], which reports the integration for every verb that
    /// keys one.
    pub fn method(&self, http_method: &str) -> Result<&MethodEntry, String> {
        self.stored_method(http_method)
            .ok_or_else(|| NO_SUCH_METHOD.to_string())
    }

    /// The same lookup as [`Self::method`], for a call that WRITES on the method it needs —
    /// one of its method responses, or its integration slot (`PutIntegration` attaches one,
    /// `DeleteIntegration` clears it).
    pub fn method_mut(&mut self, http_method: &str) -> Result<&mut MethodEntry, String> {
        self.stored_method_mut(http_method)
            .ok_or_else(|| NO_SUCH_METHOD.to_string())
    }

    /// The method a `.../methods/{httpMethod}/integration[/responses/{statusCode}]` address
    /// names, for a call that needs that method's INTEGRATION to already stand.
    ///
    /// An integration is keyed by the HTTP method it serves, so an HTTP VERB addresses one
    /// whether or not a method stands under it: the record such a call could not produce is
    /// the integration ([`NO_SUCH_INTEGRATION`]), which is the same sentence the empty slot
    /// below a method that DOES stand says ([`MethodEntry::integration`]). A verb that is not
    /// an HTTP method keys no integration of its own — it can only name a stored method — so
    /// where no method stands under it the identifier reported is the METHOD, as it is for the
    /// calls that need the method itself ([`Self::method`]). See this module's header.
    pub fn method_of_an_integration(&self, http_method: &str) -> Result<&MethodEntry, String> {
        self.stored_method(http_method)
            .ok_or_else(|| no_integration_under(http_method))
    }

    /// The same lookup as [`Self::method_of_an_integration`], for a call that WRITES through
    /// the integration it needs — one of that integration's responses, or a patch of the
    /// integration itself.
    pub fn method_of_an_integration_mut(
        &mut self,
        http_method: &str,
    ) -> Result<&mut MethodEntry, String> {
        let refusal = no_integration_under(http_method);
        self.stored_method_mut(http_method).ok_or(refusal)
    }
}

impl MethodEntry {
    /// The integration this method carries, or the sentence an address below an empty slot
    /// is refused with.
    ///
    /// An integration carries no identifier of its own — it is the ONE record the method
    /// holds — so the slot being empty is what makes it absent, and a call that needs it
    /// reports exactly that, the same sentence it reports for an HTTP verb that keys no
    /// standing integration at all ([`ResourceEntry::method_of_an_integration`]).
    pub fn integration(&self) -> Result<&GetIntegrationOutput, String> {
        self.integration
            .as_ref()
            .ok_or_else(|| NO_SUCH_INTEGRATION.to_string())
    }

    /// The same lookup as [`Self::integration`], for a call that WRITES through the
    /// integration — one of its integration responses.
    pub fn integration_mut(&mut self) -> Result<&mut GetIntegrationOutput, String> {
        self.integration
            .as_mut()
            .ok_or_else(|| NO_SUCH_INTEGRATION.to_string())
    }
}
