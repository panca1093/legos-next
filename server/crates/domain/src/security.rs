/// A paired device that presented a valid token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    /// Whether it may use terminals.
    pub terminal: bool,
}
