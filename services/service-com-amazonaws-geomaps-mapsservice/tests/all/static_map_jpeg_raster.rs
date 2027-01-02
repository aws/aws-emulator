// SPDX-License-Identifier: CC0-1.0

//! `GetStaticMap`'s raster rules are pinned beside each other in
//! `static_map_raster.rs`, not here: that suite carries the encoding rule (an
//! imagery-backed style is a photograph served as `image/jpeg`, a vector-drawn
//! one a drawing served as `image/png`), the size ladder over the modelled
//! `Width`/`Height` range that proves the payload is a render rather than a
//! constant, and the frame-to-frame comparisons, while `boundary_validation.rs`
//! checks the decoded raster against the pixel size each request asked for.
//! This file deliberately carries no case of its own, so those rules are checked
//! once.
