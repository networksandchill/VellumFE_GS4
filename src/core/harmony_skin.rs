//! Skin-asset rendering for the harmony generator.
//!
//! Renders the four images of a "matching skin" — panel background, a
//! darker panel variant, a nine-slice frame, and an accented frame — as raw
//! RGBA buffers, colored from the same harmony as the generated text so the
//! chrome and the words belong together. Ported from the Skin assets tab of
//! Niffy's vellum-palette-harmony.html prototype.
//!
//! Everything here is deterministic pure math (the grain noise uses a fixed
//! LCG, not a real RNG) so previews, written files, and tests always agree.
//! PNG encoding and file layout live in `config::skins`; this module never
//! touches the filesystem.

#[cfg(test)]
mod tests {}
