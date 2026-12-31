//! OpenStreetMap input.

pub(crate) mod ids;
pub(crate) mod par;
pub mod pbf;
mod protobuf;
pub(crate) mod ways;

#[cfg(test)]
mod tests;
