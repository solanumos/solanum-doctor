use serde::{Deserialize, Serialize};

use crate::drives::Drive;
use crate::kernel::Kernel;
use crate::key::Key;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Read {
    pub drives: Option<Result<Vec<Drive>, String>>,
    pub key: Option<Result<Key, String>>,
    pub kernel: Option<Result<Kernel, String>>,
}
