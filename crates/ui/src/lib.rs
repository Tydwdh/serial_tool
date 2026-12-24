//! GPUI design system shared by Hardware Workbench presentation crates.
//!
//! `theme` holds semantic tokens (colors, typography, spacing); `icons` is an
//! inline SVG icon set; `components` and `controls` contain stateless, style-driven
//! building blocks. No business logic or Workbench state lives here.

pub mod components;
pub mod controls;
pub mod icons;
pub mod sliding;
pub mod text_input;
pub mod theme;

pub use text_input::TextInput;
