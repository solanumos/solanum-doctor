use serde::{Deserialize, Serialize};

use crate::drives::Drive;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Read {
    pub drives: Option<Result<Vec<Drive>, String>>,
}
