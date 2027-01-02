//! OpenStreetMap input.

pub(crate) mod budget;
pub(crate) mod ids;
pub(crate) mod par;
pub mod pbf;
mod protobuf;
pub(crate) mod ways;

#[cfg(test)]
mod odd_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) mod written;
