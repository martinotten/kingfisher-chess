//! The order in which successful writes replaced one file.

/// Rising number assigned to each successful write of a file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WriteOrder(u64);

impl WriteOrder {
    /// Builds an order from its numeric value.
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    /// The numeric value, mainly for display and tests.
    pub const fn get(self) -> u64 {
        self.0
    }
}
