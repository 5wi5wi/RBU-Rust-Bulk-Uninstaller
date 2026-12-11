//! Micro-benchmarks for discovery, uninstaller and junk-scan hot paths.

use std::hint::black_box;
use std::path::PathBuf;
use std::sync::Arc;

use criterion::{criterion_group, criterion_main, BatchSize, Criterion};

use rbu_core::command::parse_command;
use rbu_core::dedupe::dedupe;
use rbu_core::heuristics::InstallerHeuristics;
use rbu_core::model::{AppEntry, AppSource};
use rbu_core::paths::SystemPaths;
use rbu_core::ports::{RealFileSystem, RegistryHive, RegistryKey, RegistryView};
use rbu_core::providers::steam_vdf;
use rbu_core::safety::{PathRole, RegistryRole, SafetyEngine};
use rbu_core::util::{normalize_name_key, normalize_path_key, path_is_within};

const APP_COUNT: usize = 500;

const SOURCES: [AppSource; 8] = [
    AppSource::Msi,
    AppSource::Registry,
    AppSource::AppX,
    AppSource::Winget,
    AppSource::Chocolatey,
    AppSource::Scoop,
    AppSource::Steam,
    AppSource::Orphaned,
];

/// 1,000 entries: each logical app is reported by two providers.
fn mixed_source_apps() -> Vec<AppEntry> {
    let mut apps = Vec::with_capacity(APP_COUNT * 2);
    for index in 0..APP_COUNT {
        let name = format!("Vendor Suite {index:04}");
        let publisher = format!("Publisher {}", index % 73);
        let version = format!("{}.{}.{}", index % 11, index % 7, index % 5);
        let location = PathBuf::from(format!(
            r"C:\Program Files\Vendor {}\VendorSuite{index:04}",
            index % 73
        ));
        for (offset, source) in [
            SOURCES[index % SOURCES.len()],
            SOURCES[(index + 1) % SOURCES.len()],
        ]
        .into_iter()
        .enumerate()
        {
            let mut app = AppEntry::new(format!("bench:{index}:{offset}"), name.clone(), source);
            app.publisher = Some(publisher.clone());
            app.version = Some(version.clone());
            app.install_location = Some(location.clone());
            app.uninstall_string = Some(format!(r#""{}\uninstall.exe" /S"#, location.display()));
            app.estimated_size_bytes = Some(50_000_000 + index as u64 * 4_096);
            apps.push(app);
        }
    }
    apps
}

fn uninstall_commands() -> Vec<String> {
    (0..APP_COUNT)
        .map(|index| {
            let location = format!(r"C:\Program Files\Vendor {}\App {index}", index % 73);
            match index % 5 {
                0 => format!(
                    r"msiexec.exe /x {{{:08X}-1111-2222-3333-444444444444}} /qn",
                    index
                ),
                1 => format!(r#""{location}\unins000.exe" /VERYSILENT /NORESTART"#),
                2 => format!(r#""{location}\uninstall.exe" /S"#),
                3 => format!(r#""{location}\Update.exe" --uninstall -s"#),
                _ => format!(r#""{location}\setup.exe" /uninstall /quiet /norestart"#),
            }
        })
        .collect()
}

fn heuristic_apps() -> Vec<AppEntry> {
    uninstall_commands()
        .into_iter()
        .enumerate()
        .map(|(index, command)| {
            let mut app = AppEntry::new(
                format!("heuristic:{index}"),
                format!("Heuristic App {index}"),
                AppSource::Registry,
            );
            app.uninstall_string = Some(command);
            app
        })
        .collect()
}

fn library_vdf(libraries: usize) -> String {
    let mut document = String::from("\"libraryfolders\"\n{\n");
    for index in 0..libraries {
        document.push_str(&format!(
            "\t\"{index}\"\n\t{{\n\t\t\"path\"\t\t\"D:/SteamLibrary{index}\"\n\t\t\"label\"\t\t\"\"\n\t\t\"contentid\"\t\t\"{}\"\n\t\t\"totalsize\"\t\t\"0\"\n\t\t\"apps\"\n\t\t{{\n\t\t\t\"{}\"\t\t\"{}\"\n\t\t}}\n\t}}\n",
            index,
            220_000 + index,
            10_000 + index
        ));
    }
    document.push_str("}\n");
    document
}

fn bench_key_normalization(c: &mut Criterion) {
    let paths: Vec<PathBuf> = (0..APP_COUNT)
        .map(|index| {
            PathBuf::from(format!(
                r"C:\Program Files\Vendor {}\VendorSuite{index:04}\app.exe",
                index % 73
            ))
        })
        .collect();
    let names: Vec<String> = (0..APP_COUNT)
        .map(|index| format!("Vendor  Suite {index:04}  Edition"))
        .collect();

    c.bench_function("normalize_path_key_500_paths", |b| {
        b.iter(|| {
            for path in &paths {
                black_box(normalize_path_key(black_box(path)));
            }
        })
    });
    c.bench_function("normalize_name_key_500_names", |b| {
        b.iter(|| {
            for name in &names {
                black_box(normalize_name_key(black_box(name)));
            }
        })
    });
    c.bench_function("path_is_within_500_pairs", |b| {
        b.iter(|| {
            for path in &paths {
                let key = normalize_path_key(path);
                black_box(path_is_within(
                    black_box(&key),
                    black_box("c:\\program files"),
                ));
            }
        })
    });
}

fn bench_dedupe(c: &mut Criterion) {
    let apps = mixed_source_apps();
    c.bench_function("dedupe_1000_mixed_source_apps", |b| {
        b.iter_batched(
            || apps.clone(),
            |apps| black_box(dedupe(black_box(apps))),
            BatchSize::SmallInput,
        )
    });
}

fn bench_command_and_heuristics(c: &mut Criterion) {
    let fs = RealFileSystem;
    let commands = uninstall_commands();
    c.bench_function("parse_500_uninstall_commands", |b| {
        b.iter(|| {
            for command in &commands {
                black_box(parse_command(black_box(command), &fs));
            }
        })
    });

    let heuristics = InstallerHeuristics::new(Arc::new(RealFileSystem));
    let apps = heuristic_apps();
    c.bench_function("classify_500_uninstallers", |b| {
        b.iter_batched(
            || apps.clone(),
            |mut apps| {
                heuristics.apply_all(black_box(&mut apps));
                black_box(apps.len())
            },
            BatchSize::SmallInput,
        )
    });
}

fn bench_steam_vdf(c: &mut Criterion) {
    let document = library_vdf(64);
    c.bench_function("parse_steam_library_vdf_64_libraries", |b| {
        b.iter(|| {
            black_box(steam_vdf::parse(black_box(document.as_str())).expect("fixture is valid VDF"))
        })
    });
}

fn bench_junk_safety(c: &mut Criterion) {
    let temp = tempfile::TempDir::new().expect("temp dir");
    let paths = SystemPaths::for_test(temp.path());
    let fs = RealFileSystem;

    let remaining: Vec<AppEntry> = (0..1_500)
        .map(|index| {
            let mut app = AppEntry::new(
                format!("remaining:{index}"),
                format!("Remaining App {index:04}"),
                AppSource::Registry,
            );
            app.publisher = Some(format!("Publisher {}", index % 73));
            app.install_location = Some(temp.path().join(format!(
                r"Program Files\Remaining Vendor {}\App{index:04}",
                index % 73
            )));
            app.registry_key = Some(RegistryKey::new(
                RegistryHive::Hkcu,
                RegistryView::Native64,
                format!(r"Software\RemainingVendor{}\App{index:04}", index % 73),
            ));
            app
        })
        .collect();

    let removed: Vec<(AppEntry, PathBuf, RegistryKey)> = (0..APP_COUNT)
        .map(|index| {
            let name = format!("Removed App {index:04}");
            let mut app = AppEntry::new(
                format!("removed:{index}"),
                name.clone(),
                AppSource::Registry,
            );
            app.publisher = Some(format!("Publisher {}", index % 73));
            let location = temp.path().join(format!(
                r"Program Files\Removed Vendor {}\App{index:04}",
                index % 73
            ));
            app.install_location = Some(location.clone());
            let key = RegistryKey::new(
                RegistryHive::Hkcu,
                RegistryView::Native64,
                format!(r"Software\RemovedVendor{}\App{index:04}", index % 73),
            );
            app.registry_key = Some(key.clone());
            (app, location.join("leftover.cache"), key)
        })
        .collect();

    let engine = SafetyEngine::new(&fs, &paths, &remaining);
    c.bench_function("safety_assess_500_paths_against_1500_installed", |b| {
        b.iter(|| {
            for (app, candidate, _) in &removed {
                black_box(engine.assess_path(
                    black_box(app),
                    black_box(candidate),
                    &PathRole::InstallDirectory,
                ));
            }
        })
    });
    c.bench_function(
        "safety_assess_500_registry_keys_against_1500_installed",
        |b| {
            b.iter(|| {
                for (app, _, key) in &removed {
                    black_box(engine.assess_registry(
                        black_box(app),
                        black_box(key),
                        RegistryRole::AppKey,
                    ));
                }
            })
        },
    );
}

criterion_group!(
    hotpaths,
    bench_key_normalization,
    bench_dedupe,
    bench_command_and_heuristics,
    bench_steam_vdf,
    bench_junk_safety
);
criterion_main!(hotpaths);
