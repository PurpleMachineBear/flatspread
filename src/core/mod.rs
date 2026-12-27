//! Turns a raw overhead capture into flat, clean pages.

pub mod blur;
pub mod clean;
pub mod contour;
pub mod glare;
pub mod img;
pub mod laser;
pub mod layout;
pub mod light;
pub mod mend;
pub mod pipeline;
pub mod render;
pub mod shape;
pub mod surface;
#[cfg(test)]
pub mod tests;

pub use pipeline::{process, Options, Page};
pub use shape::Shape;
