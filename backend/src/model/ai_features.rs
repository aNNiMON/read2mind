use core::fmt;

use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AiFeature {
    Summary,
    Mindmap,
}

impl fmt::Display for AiFeature {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "{}",
            match self {
                Self::Summary => "summary",
                Self::Mindmap => "mindmap",
            }
        )
    }
}

impl TryFrom<&str> for AiFeature {
    type Error = String;

    fn try_from(s: &str) -> Result<Self, Self::Error> {
        match s {
            "summary" => Ok(Self::Summary),
            "mindmap" => Ok(Self::Mindmap),
            _ => Err(format!("unknown AI feature: {s}")),
        }
    }
}
