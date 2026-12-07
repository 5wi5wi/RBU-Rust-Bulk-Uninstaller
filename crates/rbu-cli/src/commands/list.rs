use rbu_core::DiscoveryReport;

use crate::cli::ListArgs;
use crate::commands::{installer_name, source_name};
use crate::context::Context;
use crate::exit::{CommandError, ExitStatus};
use crate::output;

pub fn run(args: ListArgs, context: &Context) -> Result<ExitStatus, CommandError> {
    let report = context.discovery.discover();
    for failure in &report.failures {
        eprintln!("warning: {}: {}", failure.provider, failure.message);
    }

    let query = args.filter.unwrap_or_default().to_ascii_lowercase();
    let apps: Vec<_> = report
        .apps
        .into_iter()
        .filter(|app| args.all || !app.is_system_component)
        .filter(|app| args.source.is_none_or(|source| app.source == source))
        .filter(|app| {
            query.is_empty()
                || app.id.to_ascii_lowercase().contains(&query)
                || app.display_name.to_ascii_lowercase().contains(&query)
                || app
                    .publisher
                    .as_deref()
                    .is_some_and(|publisher| publisher.to_ascii_lowercase().contains(&query))
        })
        .collect();

    if args.json {
        return output::print_json(
            &DiscoveryReport {
                apps,
                failures: report.failures,
            },
            true,
        )
        .map(|()| ExitStatus::Success);
    }

    let mut text = String::from("ID\tNAME\tVERSION\tSOURCE\tINSTALLER\tSIZE\n");
    for app in &apps {
        text.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\n",
            output::cell(&app.id),
            output::cell(&app.display_name),
            output::cell(output::optional(app.version.as_deref())),
            source_name(app.source),
            installer_name(app.installer_type),
            app.estimated_size_bytes
                .map(human_size)
                .unwrap_or_else(|| "-".into()),
        ));
    }
    text.push_str(&format!(
        "\n{} application(s), {} provider failure(s)\n",
        apps.len(),
        report.failures.len()
    ));
    output::print_text(&text).map(|()| ExitStatus::Success)
}

fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit + 1 < UNITS.len() {
        value /= 1000.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::human_size;

    #[test]
    fn formats_human_readable_sizes() {
        assert_eq!(human_size(512), "512 B");
        assert_eq!(human_size(13_500_000), "13.5 MB");
        assert_eq!(human_size(1_500_000_000), "1.5 GB");
    }
}
