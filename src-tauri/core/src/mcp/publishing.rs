//! What a batch started by an agent may do. Never changed by a tool.

pub const STORE_PUBLISHING: &str = "mcp_publishing";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Publishing {
    /// The user approves each batch in the app.
    #[default]
    Ask,
    Private,
    Allowed,
}

impl Publishing {
    pub fn parse(value: &str) -> Option<Self> {
        [Self::Ask, Self::Private, Self::Allowed].into_iter().find(|p| p.name() == value)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Private => "private",
            Self::Allowed => "allowed",
        }
    }
}
