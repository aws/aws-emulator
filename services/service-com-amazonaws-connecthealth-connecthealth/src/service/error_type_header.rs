// SPDX-License-Identifier: CC0-1.0

//! WHAT the `x-amzn-errortype` response header of this service carries, and what it does NOT.
//!
//! A `restJson1` client resolves a failure's error SHAPE from that header, and the framework's
//! renderers write a shape's bare NAME into it — no namespace and no locator suffix. That is
//! what this service answers with: its recorded refusals name the shape bare, and nothing in
//! this crate appends a locator to it. This is written down because the question has been asked
//! of this service and the model states no serialized form for the header at all: a replay of
//! the recorded refusals reports the header's recorded value only as a shape, never as a value,
//! so a locator chosen here would be an invented wire fact rather than an emulated one — and the
//! refusals that DO carry something the framework's renderers would not write carry a different
//! shape NAME rather than a qualified one ([`super::error_type_locator`], where that is stated).
//!
//! WHICH shape the header names is therefore the one question about it this crate answers, and
//! [`super::error_type_locator`] is where it is answered: the plane that served the request
//! decides, so the three operations fronted by the tagging stack name that stack's own identity
//! and every other operation names the modelled shape its handler raised. Nothing about the
//! header is decided in this module; it is the signpost to the one that decides it, so a reader
//! who comes here for the question finds where it is answered.
