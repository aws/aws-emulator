// SPDX-License-Identifier: CC0-1.0

//! Single integration-test target for this crate.
//!
//! Every `tests/all/<name>.rs` beside this file is one suite, compiled as
//! `crate::<name>` — so a new suite is a new file here and nothing to declare.

automod::dir!("tests/all");
