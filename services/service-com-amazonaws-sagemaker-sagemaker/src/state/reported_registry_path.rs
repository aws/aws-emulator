// SPDX-License-Identifier: CC0-1.0

//! Intentionally empty, and declared by nothing: a file this change created and then emptied,
//! the way the relocated suites under `core/router/tests/all/` are.
//!
//! It briefly held a second reading of the registry path a response reports for a container
//! image. There is only one such reading, `super::served_registry_path` — the path is reported
//! at the address the registry holding the image is PUBLISHED at, which is what a client that
//! splits the value on its first `/` can dial — so this module says nothing and the crate
//! declares it nowhere (`crate::state` declares `served_registry_path` alone).
//!
//! The file is left without items because the tool set that wrote it can write a file but not
//! remove one; the next change able to delete a path should delete it, as the sibling
//! `served_image_registry.rs` beside it is waiting for too.
