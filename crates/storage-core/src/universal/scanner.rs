use super::types::{FileMeta, ScanStats, VolumeInfo};
use crate::error::IndexError;
use crossbeam_channel::Sender;

pub trait Scanner: Send + Sync {
    fn scan(&self, vol: &VolumeInfo, sink: Sender<FileMeta>) -> Result<ScanStats, IndexError>;
}
