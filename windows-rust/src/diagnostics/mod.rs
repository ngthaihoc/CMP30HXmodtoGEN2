pub mod redact;
pub mod report;
pub mod session;
pub mod status_contract;

pub use redact::{redact_json_value, redact_text, RedactionContext};
pub use report::{
    export_report_offline, format_text_report, ComputeReportSummary, DiagnosticReport,
    EfiEspSummary, ExportedReportPaths, GpuReportEntry, GspReportSummary, MmioRegReport,
    PcieLinkEntry, TaskReportEntry,
};
pub use session::{
    clear_pending_prompt, diag_root_dir, load_latest_session, read_pending_prompt,
    rotate_and_open_log, DiagSession,
};
pub use status_contract::{
    format_status, gen2_status_path, parse_status, read_structured_gen2_status,
    write_structured_gen2_status, LinkState, StatusCode, StatusContract,
};
