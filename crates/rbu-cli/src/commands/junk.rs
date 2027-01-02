use rbu_core::{JunkReport, JunkScanDepth};

use crate::cli::ScanJunkArgs;
use crate::context::Context;
use crate::exit::{CommandError, ExitStatus};
use crate::output;

pub fn run(args: ScanJunkArgs, context: &Context) -> Result<ExitStatus, CommandError> {
    let discovered = context.discovery().discover();
    for failure in &discovered.failures {
        output::diagnostic(format_args!(
            "warning: {}: {}",
            failure.provider, failure.message
        ));
    }

    let Some(app) = discovered
        .apps
        .iter()
        .find(|app| app.id.eq_ignore_ascii_case(&args.app_id))
        .cloned()
    else {
        return Err(CommandError::fatal(
            format!("application id not found: {}", args.app_id),
            args.json,
        ));
    };

    let uninstalled = vec![app.clone()];
    let remaining: Vec<_> = discovered
        .apps
        .into_iter()
        .filter(|entry| entry.id != app.id)
        .collect();
    let report = context
        .junk_scanner(args.junk_depth)
        .scan(&uninstalled, &remaining);
    let candidates: Vec<_> = report
        .candidates
        .into_iter()
        .filter(|candidate| candidate.confidence >= args.min_confidence)
        .collect();
    let report = JunkReport {
        candidates,
        failures: report.failures,
    };

    if args.json {
        return output::print_json(&report, true).map(|()| ExitStatus::Success);
    }

    for failure in &report.failures {
        output::diagnostic(format_args!(
            "warning: {}: {}",
            failure.label, failure.message
        ));
    }
    output::print_text(&render_text(&report, args.junk_depth)).map(|()| ExitStatus::Success)
}

fn render_text(report: &JunkReport, depth: JunkScanDepth) -> String {
    let mut text = String::from("CONFIDENCE\tREVIEW\tKIND\tDISPLAY\tTARGET\tSIZE\tMATCH\tREASON\n");
    for candidate in &report.candidates {
        let target = candidate
            .path
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned())
            .or_else(|| candidate.registry_key.as_ref().map(|key| key.path.clone()))
            .or_else(|| {
                candidate
                    .target
                    .as_ref()
                    .map(|path| path.to_string_lossy().into_owned())
            })
            .unwrap_or_default();
        text.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            candidate.confidence.label(),
            if candidate.requires_review {
                "review"
            } else {
                ""
            },
            candidate.kind.label(),
            output::cell(&candidate.display),
            output::cell(&target),
            candidate
                .size_bytes
                .map(|size| size.to_string())
                .unwrap_or_else(|| "-".into()),
            output::cell(&candidate.match_reason),
            output::cell(&candidate.reasons.join("; ")),
        ));
    }
    text.push_str(&format!(
        "\n{} candidate(s) at {} depth\n",
        report.candidates.len(),
        depth
    ));
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use rbu_core::{JunkCandidate, JunkKind};

    fn candidate() -> JunkCandidate {
        JunkCandidate {
            id: "junk:test".into(),
            app_ids: vec!["app".into()],
            kind: JunkKind::InstallDirectory,
            path: Some(std::path::PathBuf::from(r"C:\Program Files\Demo")),
            registration: None,
            curated: None,
            registry_key: None,
            target: None,
            display: "Demo".into(),
            size_bytes: Some(1024),
            file_count: Some(1),
            contents: None,
            confidence: rbu_core::ConfidenceLevel::VeryGood,
            match_reason: "Exact install directory of Demo.".into(),
            exact_auto_select: true,
            hard_blocked: false,
            reasons: vec!["exact install location of removed app".into()],
            selected_by_default: true,
            requires_review: false,
            public_launcher: false,
            manual_only: false,
            reparse_point: false,
        }
    }

    #[test]
    fn text_output_names_the_depth_and_match_reason() {
        let report = JunkReport {
            candidates: vec![candidate()],
            failures: Vec::new(),
        };
        let text = render_text(&report, JunkScanDepth::Advanced);
        assert!(text.contains("MATCH"), "{text}");
        assert!(text.contains("Exact install directory of Demo."), "{text}");
        assert!(text.contains("1 candidate(s) at advanced depth"), "{text}");
    }

    #[test]
    fn json_always_serializes_match_reason_even_when_empty() {
        let mut candidate = candidate();
        candidate.match_reason.clear();
        let json = serde_json::to_string(&candidate).unwrap();
        assert!(json.contains("\"match_reason\":\"\""), "{json}");
    }
}
