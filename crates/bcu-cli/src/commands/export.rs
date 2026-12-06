use std::path::Path;

use crate::cli::ExportArgs;
use crate::commands::installer_name;
use crate::context::Context;
use crate::csv;
use crate::exit::{CommandError, ExitStatus};
use crate::output;

const CSV_HEADER: &[&str] = &[
    "id",
    "display_name",
    "publisher",
    "version",
    "install_date",
    "install_location",
    "source",
    "installer_type",
    "architecture",
    "estimated_size_bytes",
    "certificate_status",
    "quiet_support",
];

pub fn run(args: ExportArgs, context: &Context) -> Result<ExitStatus, CommandError> {
    let extension = args
        .path
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.to_ascii_lowercase());
    if !matches!(extension.as_deref(), Some("json" | "csv")) {
        return Err(CommandError::usage("export path must end in .json or .csv"));
    }

    let report = context.discovery.discover();
    for failure in &report.failures {
        eprintln!("warning: {}: {}", failure.provider, failure.message);
    }

    let bytes = if extension.as_deref() == Some("json") {
        serde_json::to_vec_pretty(&report).map_err(|error| {
            CommandError::fatal(format!("failed to encode JSON: {error}"), false)
        })?
    } else {
        csv_bytes(&report)
    };

    if let Some(parent) = args
        .path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        context.writer.create_dir_all(parent).map_err(|error| {
            CommandError::fatal(
                format!("failed to create {}: {error}", parent.display()),
                false,
            )
        })?;
    }
    context.writer.write(&args.path, &bytes).map_err(|error| {
        CommandError::fatal(
            format!("failed to write {}: {error}", args.path.display()),
            false,
        )
    })?;

    output::print_text(&format!("{}\n", args.path.display())).map(|()| ExitStatus::Success)
}

fn csv_bytes(report: &bcu_core::DiscoveryReport) -> Vec<u8> {
    let mut text = String::new();
    let header: Vec<String> = CSV_HEADER
        .iter()
        .map(|value| (*value).to_string())
        .collect();
    text.push_str(&csv::line(&header));
    text.push_str("\r\n");
    for app in &report.apps {
        let values = vec![
            app.id.clone(),
            app.display_name.clone(),
            app.publisher.clone().unwrap_or_default(),
            app.version.clone().unwrap_or_default(),
            app.install_date
                .map(|date| date.to_string())
                .unwrap_or_default(),
            path_text(app.install_location.as_deref()),
            crate::commands::source_name(app.source),
            installer_name(app.installer_type),
            format!("{:?}", app.architecture).to_ascii_lowercase(),
            app.estimated_size_bytes
                .map(|value| value.to_string())
                .unwrap_or_default(),
            format!("{:?}", app.certificate_status).to_ascii_lowercase(),
            format!("{:?}", app.quiet_support).to_ascii_lowercase(),
        ];
        text.push_str(&csv::line(&values));
        text.push_str("\r\n");
    }
    text.into_bytes()
}

fn path_text(path: Option<&Path>) -> String {
    path.map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default()
}
