pub mod analyze;
pub mod convert;
pub mod decode;
pub mod execute;
pub mod plan;
pub mod registry;
pub mod types;

pub use analyze::{parse_df_output, wsl_analyze};
pub use convert::wsl_convert_nonsparse;
pub use decode::decode_wsl_output;
pub use execute::wsl_compact_execute;
pub use plan::{get_disk_free_bytes, verify_vhdx_file_signature, wsl_compact_plan, VHDX_SIGNATURE};
pub use registry::{check_is_sparse_file, normalize_base_path, parse_distro_entry, wsl_list};
pub use types::*;
