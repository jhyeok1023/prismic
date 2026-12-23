//! prismic 자체 스킨 형식(`.pskin`). 명세는 docs/skin-format.md, 결정은 docs/adr/0040-native-skin-format.md.

#![forbid(unsafe_code)]

pub mod compile;
pub mod ease;
pub mod expand;
pub mod expr;
pub mod load;
pub mod model;
pub mod names;
pub mod spring;
pub mod syntax;
pub mod tree;
pub mod tween;

pub use compile::{Compiled, Settings};
pub use load::load;
pub use model::CompiledSkin;
pub use tree::{Diagnostic, Diagnostics, Loc, Node, Prop, SourceFiles, Value};

#[cfg(test)]
mod tests;
