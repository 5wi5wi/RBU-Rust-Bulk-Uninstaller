use std::path::PathBuf;

use rbu_core::model::{AppEntry, AppSource, CertificateStatus, DiskUsage, SignatureInfo};
use rbu_core::{RegistryHive, RegistryKey, RegistryView};
use rbu_gui::i18n::UiLanguage;
use rbu_gui::state::search_query::{SearchField, SearchMode, SearchOptions, SearchQuery};
use rbu_gui::state::sort::{SortKey, SortSpec};
use rbu_gui::state::view_model::AppListModel;

const EN: UiLanguage = UiLanguage::En;

fn app(id: &str, name: &str, publisher: Option<&str>, source: AppSource) -> AppEntry {
    let mut app = AppEntry::new(id, name, source);
    app.publisher = publisher.map(str::to_owned);
    app.install_location = Some(PathBuf::from(format!(r"C:\Apps\{id}")));
    app
}

fn catalog() -> Vec<AppEntry> {
    let mut apps = vec![
        app("a-arabic", "متصفح النور", Some("ناشر"), AppSource::Registry),
        app("b-cjk", "微信输入法", Some("腾讯"), AppSource::Registry),
        app(
            "c-cyrillic",
            "Яндекс Браузер",
            Some("Яндекс"),
            AppSource::Msi,
        ),
        app(
            "d-accent",
            "Café Crème",
            Some("Éditeur Café"),
            AppSource::Msi,
        ),
        app("e-upper", "ÄPFEL", Some("MÜLLER"), AppSource::Registry),
        app(
            "f-turkish",
            "İstanbul Işık",
            Some("İnkılap"),
            AppSource::Winget,
        ),
        app("g-sharp", "Straße Groß", Some("Weiß"), AppSource::Registry),
        app(
            "h-microsoft",
            "Microsoft Edge",
            Some("Microsoft Corporation"),
            AppSource::Registry,
        ),
        app("i-micro", "Micro Studio", Some("Acme"), AppSource::Registry),
        app("j-mic", "Mic Helper", Some("Acme"), AppSource::Msi),
        app("k-m", "M Desc", Some("Zed"), AppSource::Registry),
        app("l-micron", "Micron Tool", Some("Acme"), AppSource::Registry),
        app("m-other", "Vendor Tool", Some("Other"), AppSource::Registry),
        app("n-note", "Note App", None, AppSource::Registry),
    ];
    for app in &mut apps {
        match app.id.as_str() {
            "i-micro" | "l-micron" => {
                app.install_location = Some(PathBuf::from(format!(r"C:\Program Files\{}", app.id)));
            }
            _ => {}
        }
    }
    for app in &mut apps {
        let path = match app.id.as_str() {
            "i-micro" => Some(r"Software\Acme\Micro"),
            "l-micron" => Some(r"Software\Acme\Micron"),
            "m-other" => Some(r"Software\Other\Vendor"),
            _ => None,
        };
        if let Some(path) = path {
            app.registry_key = Some(RegistryKey::new(
                RegistryHive::Hklm,
                RegistryView::Native64,
                path.to_owned(),
            ));
        }
    }
    for app in &mut apps {
        match app.id.as_str() {
            "i-micro" => app.estimated_size_bytes = Some(100),
            "l-micron" => app.estimated_size_bytes = Some(200),
            "h-microsoft" => app.estimated_size_bytes = Some(300),
            _ => {}
        }
    }
    apps
}

fn fixture_model() -> AppListModel {
    let mut model = AppListModel::default();
    model.set_apps(catalog(), EN);
    model
}

fn ids(model: &AppListModel) -> Vec<String> {
    model
        .filtered_indices
        .iter()
        .map(|&index| model.apps[index].id.clone())
        .collect()
}

fn expected(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

fn search(
    model: &mut AppListModel,
    query: &str,
    field: SearchField,
    mode: SearchMode,
    invert: bool,
) {
    model.set_search_options(
        SearchOptions {
            field,
            mode,
            invert,
        },
        EN,
    );
    model.set_search(query.to_owned(), EN);
}

fn ranges(
    query: &str,
    field: SearchField,
    mode: SearchMode,
    target: SearchField,
    text: &str,
) -> Vec<(usize, usize)> {
    let query = SearchQuery::parse(
        query,
        SearchOptions {
            field,
            mode,
            invert: false,
        },
        EN,
    )
    .expect("valid query");
    query
        .highlight_ranges(target, text)
        .into_iter()
        .map(|range| (range.start, range.end))
        .collect()
}

#[test]
fn golden_ranked_ids_prefix_narrowing_and_widening() {
    let mut model = fixture_model();
    assert_eq!(
        ids(&model),
        expected(&[
            "d-accent",
            "f-turkish",
            "k-m",
            "j-mic",
            "i-micro",
            "l-micron",
            "h-microsoft",
            "n-note",
            "g-sharp",
            "m-other",
            "e-upper",
            "c-cyrillic",
            "a-arabic",
            "b-cjk",
        ])
    );

    search(
        &mut model,
        "microsoft",
        SearchField::Any,
        SearchMode::Contains,
        false,
    );
    assert_eq!(ids(&model), expected(&["h-microsoft"]));

    search(
        &mut model,
        "micro acme",
        SearchField::Any,
        SearchMode::Contains,
        false,
    );
    assert_eq!(ids(&model), expected(&["i-micro", "l-micron"]));

    search(
        &mut model,
        "m",
        SearchField::Name,
        SearchMode::Contains,
        false,
    );
    let m = ids(&model);
    assert_eq!(
        m,
        expected(&[
            "k-m",
            "j-mic",
            "i-micro",
            "l-micron",
            "h-microsoft",
            "d-accent",
        ])
    );
    search(
        &mut model,
        "mi",
        SearchField::Name,
        SearchMode::Contains,
        false,
    );
    let mi = ids(&model);
    assert_eq!(
        mi,
        expected(&["j-mic", "i-micro", "l-micron", "h-microsoft"])
    );
    search(
        &mut model,
        "mic",
        SearchField::Name,
        SearchMode::Contains,
        false,
    );
    let mic = ids(&model);
    assert_eq!(
        mic,
        expected(&["j-mic", "i-micro", "l-micron", "h-microsoft"])
    );
    search(
        &mut model,
        "micro",
        SearchField::Name,
        SearchMode::Contains,
        false,
    );
    let micro = ids(&model);
    assert_eq!(micro, expected(&["i-micro", "l-micron", "h-microsoft"]));

    search(
        &mut model,
        "mic",
        SearchField::Name,
        SearchMode::Contains,
        false,
    );
    assert_eq!(ids(&model), mic);
    search(
        &mut model,
        "mi",
        SearchField::Name,
        SearchMode::Contains,
        false,
    );
    assert_eq!(ids(&model), mi);
    search(
        &mut model,
        "m",
        SearchField::Name,
        SearchMode::Contains,
        false,
    );
    assert_eq!(ids(&model), m);

    search(
        &mut model,
        "zzz-no-such",
        SearchField::Any,
        SearchMode::Contains,
        false,
    );
    assert!(ids(&model).is_empty());
}

#[test]
fn golden_field_modes_regex_invert_and_highlight_spans() {
    let mut model = fixture_model();

    search(
        &mut model,
        "äpfel",
        SearchField::Name,
        SearchMode::Exact,
        false,
    );
    assert_eq!(ids(&model), expected(&["e-upper"]));
    assert_eq!(
        ranges(
            "äpfel",
            SearchField::Name,
            SearchMode::Exact,
            SearchField::Name,
            "ÄPFEL"
        ),
        vec![(0, 6)]
    );

    search(
        &mut model,
        "éditeur café",
        SearchField::Publisher,
        SearchMode::Exact,
        false,
    );
    assert_eq!(ids(&model), expected(&["d-accent"]));
    assert_eq!(
        ranges(
            "éditeur café",
            SearchField::Publisher,
            SearchMode::Exact,
            SearchField::Publisher,
            "Éditeur Café"
        ),
        vec![(0, 14)]
    );

    search(
        &mut model,
        "program files",
        SearchField::Path,
        SearchMode::Contains,
        false,
    );
    assert_eq!(ids(&model), expected(&["i-micro", "l-micron"]));

    search(
        &mut model,
        "acme",
        SearchField::Registry,
        SearchMode::Contains,
        false,
    );
    assert_eq!(ids(&model), expected(&["i-micro", "l-micron"]));

    search(
        &mut model,
        "^vendor tool$",
        SearchField::Any,
        SearchMode::Regex,
        false,
    );
    assert_eq!(ids(&model), expected(&["m-other"]));
    assert_eq!(
        ranges(
            "^vendor tool$",
            SearchField::Any,
            SearchMode::Regex,
            SearchField::Name,
            "Vendor Tool"
        ),
        vec![(0, 11)]
    );

    search(
        &mut model,
        "^acme$",
        SearchField::Publisher,
        SearchMode::Regex,
        false,
    );
    assert_eq!(ids(&model), expected(&["j-mic", "i-micro", "l-micron"]));
    assert_eq!(
        ranges(
            "^acme$",
            SearchField::Publisher,
            SearchMode::Regex,
            SearchField::Publisher,
            "Acme"
        ),
        vec![(0, 4)]
    );

    search(
        &mut model,
        "acme",
        SearchField::Publisher,
        SearchMode::Contains,
        true,
    );
    assert_eq!(
        ids(&model),
        expected(&[
            "d-accent",
            "f-turkish",
            "k-m",
            "h-microsoft",
            "n-note",
            "g-sharp",
            "m-other",
            "e-upper",
            "c-cyrillic",
            "a-arabic",
            "b-cjk",
        ])
    );
    let inverted = SearchQuery::parse(
        "acme",
        SearchOptions {
            field: SearchField::Publisher,
            mode: SearchMode::Contains,
            invert: true,
        },
        EN,
    )
    .expect("valid query");
    assert!(inverted
        .highlight_ranges(SearchField::Publisher, "Acme")
        .is_empty());
    assert!(model
        .highlight_ranges(SearchField::Publisher, "Acme")
        .is_empty());
}

#[test]
fn golden_unicode_case_folding_and_multibyte_highlight_spans() {
    let mut model = fixture_model();

    assert_eq!(
        ranges(
            "café",
            SearchField::Name,
            SearchMode::Contains,
            SearchField::Name,
            "Café Crème"
        ),
        vec![(0, 5)]
    );
    assert_eq!(
        ranges(
            "äpfel",
            SearchField::Name,
            SearchMode::Contains,
            SearchField::Name,
            "ÄPFEL"
        ),
        vec![(0, 6)]
    );
    assert_eq!(
        ranges(
            "éditeur",
            SearchField::Publisher,
            SearchMode::Contains,
            SearchField::Publisher,
            "Éditeur Café"
        ),
        vec![(0, 8)]
    );
    assert_eq!(
        ranges(
            "متصفح",
            SearchField::Name,
            SearchMode::Contains,
            SearchField::Name,
            "متصفح النور"
        ),
        vec![(0, 10)]
    );
    assert_eq!(
        ranges(
            "输入法",
            SearchField::Name,
            SearchMode::Contains,
            SearchField::Name,
            "微信输入法"
        ),
        vec![(6, 15)]
    );
    assert_eq!(
        ranges(
            "яндекс",
            SearchField::Name,
            SearchMode::Contains,
            SearchField::Name,
            "Яндекс Браузер"
        ),
        vec![(0, 12)]
    );
    assert_eq!(
        ranges(
            "İstanbul",
            SearchField::Name,
            SearchMode::Contains,
            SearchField::Name,
            "İstanbul Işık"
        ),
        vec![(0, 9)]
    );
    assert!(ranges(
        "istanbul",
        SearchField::Name,
        SearchMode::Contains,
        SearchField::Name,
        "İstanbul Işık"
    )
    .is_empty());
    search(
        &mut model,
        "istanbul",
        SearchField::Name,
        SearchMode::Contains,
        false,
    );
    assert_eq!(ids(&model), expected(&["f-turkish"]));
    assert!(model
        .highlight_ranges(SearchField::Name, "İstanbul Işık")
        .is_empty());

    assert_eq!(
        ranges(
            "straße",
            SearchField::Name,
            SearchMode::Contains,
            SearchField::Name,
            "Straße Groß"
        ),
        vec![(0, 7)]
    );
    assert_eq!(
        ranges(
            "STRAẞE",
            SearchField::Name,
            SearchMode::Contains,
            SearchField::Name,
            "Straße Groß"
        ),
        vec![(0, 7)]
    );
    assert!(ranges(
        "STRASSE",
        SearchField::Name,
        SearchMode::Contains,
        SearchField::Name,
        "Straße Groß"
    )
    .is_empty());
    search(
        &mut model,
        "STRASSE",
        SearchField::Name,
        SearchMode::Contains,
        false,
    );
    assert!(ids(&model).is_empty());

    assert_eq!(
        ranges(
            "caf crème",
            SearchField::Any,
            SearchMode::Contains,
            SearchField::Name,
            "Café Crème"
        ),
        vec![(0, 3), (6, 12)]
    );
    assert_eq!(
        ranges(
            "café crème",
            SearchField::Name,
            SearchMode::Exact,
            SearchField::Name,
            "Café Crème"
        ),
        vec![(0, 12)]
    );
    assert_eq!(
        ranges(
            "^café",
            SearchField::Name,
            SearchMode::Regex,
            SearchField::Name,
            "Café Crème"
        ),
        vec![(0, 5)]
    );
    assert_eq!(
        ranges(
            "café|crème",
            SearchField::Name,
            SearchMode::Regex,
            SearchField::Name,
            "Café Crème"
        ),
        vec![(0, 5), (6, 12)]
    );
}

#[test]
fn golden_mutations_invalidate_search_and_highlights() {
    let mut model = fixture_model();
    search(
        &mut model,
        "zzbeta",
        SearchField::Any,
        SearchMode::Contains,
        false,
    );
    assert!(ids(&model).is_empty());

    model.set_note("n-note", "zzbeta build".to_owned(), EN);
    assert_eq!(ids(&model), expected(&["n-note"]));
    assert!(model
        .highlight_ranges(SearchField::Name, "Note App")
        .is_empty());

    model.set_note("n-note", "zzgamma build".to_owned(), EN);
    search(
        &mut model,
        "zzgamma",
        SearchField::Any,
        SearchMode::Contains,
        false,
    );
    assert_eq!(ids(&model), expected(&["n-note"]));
    model.set_note("n-note", String::new(), EN);
    assert!(ids(&model).is_empty());

    search(
        &mut model,
        "microsoft",
        SearchField::Any,
        SearchMode::Contains,
        false,
    );
    assert_eq!(ids(&model), expected(&["h-microsoft"]));
    assert_eq!(
        model.highlight_ranges(SearchField::Name, "Microsoft Edge"),
        vec![0..9]
    );
    model.hide_apps(&["h-microsoft".to_owned()], EN);
    assert!(ids(&model).is_empty());
    model.unhide_apps(&["h-microsoft".to_owned()], EN);
    assert_eq!(ids(&model), expected(&["h-microsoft"]));

    model.set_apps(
        vec![app(
            "h-new",
            "Microsoft New",
            Some("Contoso"),
            AppSource::Registry,
        )],
        EN,
    );
    assert_eq!(ids(&model), expected(&["h-new"]));
    assert_eq!(
        model.highlight_ranges(SearchField::Name, "Microsoft New"),
        vec![0..9]
    );
    model.set_apps(
        vec![app(
            "x-other",
            "Contoso App",
            Some("Contoso"),
            AppSource::Registry,
        )],
        EN,
    );
    assert!(ids(&model).is_empty());

    let mut enriched = fixture_model();
    enriched.sort = SortSpec {
        key: SortKey::Size,
        ascending: false,
    };
    search(
        &mut enriched,
        "micro",
        SearchField::Name,
        SearchMode::Contains,
        false,
    );
    assert_eq!(
        ids(&enriched),
        expected(&["h-microsoft", "l-micron", "i-micro"])
    );
    assert!(enriched.apply_storage(
        vec![(
            "i-micro".to_owned(),
            DiskUsage {
                program: 1_000,
                ..DiskUsage::default()
            },
        )],
        EN,
    ));
    assert_eq!(
        ids(&enriched),
        expected(&["i-micro", "h-microsoft", "l-micron"])
    );
    enriched.filters.unsigned_only = true;
    enriched.recompute(EN);
    assert!(ids(&enriched).is_empty());
    assert!(enriched.apply_background_signature(
        "h-microsoft",
        SignatureInfo {
            status: CertificateStatus::Unsigned,
            signer: None,
            catalog_signed: false,
        },
        EN,
    ));
    assert_eq!(ids(&enriched), expected(&["h-microsoft"]));
    assert_eq!(
        enriched.highlight_ranges(SearchField::Name, "Microsoft Edge"),
        vec![0..5]
    );
}

#[test]
fn language_switch_rebuilds_folded_haystacks_and_search() {
    let mut model = fixture_model();
    search(
        &mut model,
        "registre",
        SearchField::Any,
        SearchMode::Contains,
        false,
    );
    assert!(ids(&model).is_empty());

    model.recompute(UiLanguage::Fr);
    assert_eq!(
        ids(&model),
        expected(&[
            "k-m",
            "i-micro",
            "l-micron",
            "h-microsoft",
            "n-note",
            "g-sharp",
            "m-other",
            "e-upper",
            "a-arabic",
            "b-cjk",
        ])
    );

    model.recompute(EN);
    assert!(ids(&model).is_empty());
}

#[test]
fn prefix_narrowing_keeps_subsequence_only_matches() {
    let mut model = AppListModel::default();
    model.set_apps(
        vec![app(
            "subseq",
            "M x I x C",
            Some("Contoso"),
            AppSource::Registry,
        )],
        EN,
    );
    search(
        &mut model,
        "mi",
        SearchField::Name,
        SearchMode::Contains,
        false,
    );
    assert!(ids(&model).is_empty());
    search(
        &mut model,
        "mic",
        SearchField::Name,
        SearchMode::Contains,
        false,
    );
    assert_eq!(ids(&model), expected(&["subseq"]));
    search(
        &mut model,
        "mico",
        SearchField::Name,
        SearchMode::Contains,
        false,
    );
    assert!(ids(&model).is_empty());
}

#[test]
fn cached_highlight_spans_match_direct_and_invalidate() {
    let mut model = fixture_model();
    let index = model
        .apps
        .iter()
        .position(|app| app.id == "d-accent")
        .expect("fixture app");
    search(
        &mut model,
        "café",
        SearchField::Any,
        SearchMode::Contains,
        false,
    );
    let cached = model
        .highlight_spans(index, SearchField::Name)
        .map(|spans| spans.to_vec());
    assert_eq!(
        cached,
        Some(model.highlight_ranges(SearchField::Name, "Café Crème"))
    );
    let cached = model
        .highlight_spans(index, SearchField::Publisher)
        .map(|spans| spans.to_vec());
    assert_eq!(
        cached,
        Some(model.highlight_ranges(SearchField::Publisher, "Éditeur Café"))
    );

    search(
        &mut model,
        "vendor",
        SearchField::Any,
        SearchMode::Contains,
        false,
    );
    let cached = model
        .highlight_spans(index, SearchField::Name)
        .map(|spans| spans.to_vec())
        .unwrap_or_default();
    let direct = model.highlight_ranges(SearchField::Name, "Café Crème");
    assert!(direct.is_empty());
    assert_eq!(cached, direct);

    model.set_note("d-accent", "zzbeta build".to_owned(), EN);
    search(
        &mut model,
        "zzbeta",
        SearchField::Any,
        SearchMode::Contains,
        false,
    );
    let cached = model
        .highlight_spans(index, SearchField::Name)
        .map(|spans| spans.to_vec())
        .unwrap_or_default();
    assert!(cached.is_empty());
}
