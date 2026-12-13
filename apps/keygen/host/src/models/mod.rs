//! 密钥库领域模型；每个模型一个文件。

mod customer;
mod input;
mod license;
mod snapshot;

pub use customer::Customer;
pub use input::{IssueLicenseInput, IssueLicenseResult};
pub use license::LicenseKey;
pub use snapshot::{SaveSnapshotInput, Snapshot, Stats};
