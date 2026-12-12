//! The Print dialog's rows: the app's sections for `HostedPrint`, and the conversion between the
//! draft and the dialog's field values.
//!
//! The draft is the model; the fields are what the rows edit. The shared job settings (printer,
//! copies, collate, grayscale, two-sided) live in the dialog's `State`, not in the fields.

use craft::print::ui::PrintSection;
use craft::theme::variant::Tone;
use craft_ui::buttons::Button;
use craft_ui::choice::Segmented;
use craft_ui::contract::{Bind, Entry, Props as _, Show as _, ShowContainer as _, clicked};
use craft_ui::display::Text;
use craft_ui::layout_components::Row;
use craft_ui::patterns::form_dialogs::{DialogFields, FieldValue, Param, ParamKind};
use craft_ui::runtime::env::{Label, UnitKind};
use craft_ui::text::TextField;
use pdfcraft_engine::print::{self, Binding, BookletSubset, Content, Orientation, PageOrder, Subset, spool};

use super::draft::{CUSTOM_SCALE, Handling, IMAGE_DPI, PresetDraft, PrintDraft, RuleDraft, Which};
use crate::print_paper::CustomPaper;
use crate::units::Unit;

const WHICH: [(Which, &str); 5] =
    [(Which::All, "all"), (Which::Current, "current"), (Which::Range, "range"), (Which::Area, "area"), (Which::Selected, "selected")];
const HANDLING: [(Handling, &str); 5] = [
    (Handling::Size, "size"),
    (Handling::Poster, "poster"),
    (Handling::Multiple, "multiple"),
    (Handling::Booklet, "booklet"),
    (Handling::Label, "label"),
];
const SUBSET: [(Subset, &str); 3] = [(Subset::All, "all"), (Subset::Odd, "odd"), (Subset::Even, "even")];
const ORIENTATION: [(Orientation, &str); 3] =
    [(Orientation::Auto, "auto"), (Orientation::Portrait, "portrait"), (Orientation::Landscape, "landscape")];
const ORDER: [(PageOrder, &str); 5] = [
    (PageOrder::Horizontal, "horizontal"),
    (PageOrder::HorizontalReversed, "horizontal_reversed"),
    (PageOrder::Vertical, "vertical"),
    (PageOrder::VerticalReversed, "vertical_reversed"),
    (PageOrder::CutStack, "cut_stack"),
];
const BOOKLET: [(BookletSubset, &str); 3] =
    [(BookletSubset::BothSides, "both"), (BookletSubset::FrontOnly, "front"), (BookletSubset::BackOnly, "back")];
const BINDING: [(Binding, &str); 2] = [(Binding::Left, "left"), (Binding::Right, "right")];
const CONTENT: [(Content, &str); 4] = [
    (Content::Document, "document"),
    (Content::DocumentAndMarkups, "document_and_markups"),
    (Content::DocumentAndStamps, "document_and_stamps"),
    (Content::FormFieldsOnly, "form_fields_only"),
];
/// The pages-per-sheet counts the dialog offers.
const PER_SHEET: [usize; 5] = [2, 4, 6, 9, 16];
/// The id of the typed columns by rows grid among the pages-per-sheet choices.
const CUSTOM_GRID: &str = "custom";

fn id_of<T: Copy + PartialEq>(table: &[(T, &'static str)], value: T) -> &'static str {
    table.iter().find(|(v, _)| *v == value).map_or("", |(_, id)| id)
}

fn value_of<T: Copy>(table: &[(T, &'static str)], id: &str) -> Option<T> {
    table.iter().find(|(_, i)| *i == id).map(|(v, _)| *v)
}

/// The sizing tab a `handling.<id>` action names.
pub(super) fn handling_from_id(id: &str) -> Option<Handling> {
    value_of(&HANDLING, id)
}

/// The preset draft with the rows the person edited: the name, and each rule's range and picks.
fn edited_preset(mut pd: PresetDraft, f: &DialogFields, edited: &[String]) -> PresetDraft {
    let on = |key: &str| edited.iter().any(|e| e == key);
    if on("preset_name")
        && let Some(name) = f.text("preset_name")
    {
        pd.name = name.to_owned();
    }
    for (i, rule) in pd.rules.iter_mut().enumerate() {
        let id = |key: &str| format!("rule{i}.{key}");
        let slots: [(&str, &mut String); 5] = [
            ("pages", &mut rule.pages),
            ("paper", &mut rule.paper),
            ("orientation", &mut rule.orientation),
            ("size", &mut rule.size),
            ("color", &mut rule.color),
        ];
        for (key, slot) in slots {
            if on(&id(key))
                && let Some(v) = f.text(&id(key))
            {
                *slot = v.to_owned();
            }
        }
        if on(&id("scale"))
            && let Some(v) = f.number(&id("scale")).filter(|n| n.is_finite())
        {
            rule.scale = v.clamp(*CUSTOM_SCALE.start(), *CUSTOM_SCALE.end());
        }
    }
    pd
}

fn lbl(text: impl AsRef<str>) -> Label {
    Label::from(text.as_ref().to_owned())
}

/// A row label: the dialog's captions end in a colon, a row's label does not.
fn row_label(text: impl AsRef<str>) -> Label {
    lbl(text.as_ref().trim_end_matches(':'))
}

/// The options of a choice row: `labelled` pairs each value with its caption, the ids come from `table`.
fn options<T: Copy + PartialEq>(table: &[(T, &'static str)], labelled: Vec<(T, Label)>) -> Vec<(String, Label)> {
    labelled.into_iter().map(|(v, l)| (id_of(table, v).to_owned(), l)).collect()
}

fn choice(key: &str, label: Label, options: Vec<(String, Label)>, current: &str) -> Param {
    Param::new(key, label, ParamKind::choice(options, Some(current.to_owned())))
}

fn radio(key: &str, label: Label, options: Vec<(String, Label)>, current: &str) -> Param {
    Param::new(key, label, ParamKind::radio(options, Some(current.to_owned())))
}

fn check(key: &str, label: Label, on: bool) -> Param {
    Param::new(key, label, ParamKind::bool(on))
}

fn number(key: &str, label: Label, (lo, hi): (f64, f64), value: f64, step: f64, decimals: u32, unit: UnitKind) -> Param {
    Param::new(key, label, ParamKind::number(Some(lo), Some(hi), value, step, decimals)).unit(unit)
}

fn note(key: &str, text: impl AsRef<str>) -> Param {
    Param::read_only_text(key, Label::default(), lbl(text))
}

fn unit_kind(unit: Unit) -> UnitKind {
    match unit {
        Unit::Inches => UnitKind::Inches,
        Unit::Millimetres => UnitKind::Millimetres,
        Unit::Centimetres => UnitKind::Centimetres,
        Unit::Points => UnitKind::Points,
    }
}

/// A row of push buttons; a press files its id as the dialog's action. Each button is the id, its caption, whether it is
/// enabled and its tooltip.
fn button_row(key: &str, label: Label, buttons: Vec<(String, Label, bool, Option<Label>)>) -> Param {
    Param::custom(key, label, move |ui, _, cx| {
        let mut last = None;
        Row::new().show(ui, |ui, _| {
            for (id, text, enabled, tip) in &buttons {
                let mut button = Button::new(text.clone()).enabled(*enabled).id_salt("print-row-button");
                if let Some(tip) = tip {
                    button = button.tooltip(tip.clone());
                }
                let shown = button.show(ui);
                if clicked(&shown) {
                    cx.request_action(id.clone());
                }
                last = Some(shown);
            }
        });
        last.map_or_else(|| ui.response(), |b| b.response)
    })
    .full_width()
}

/// The Size, Poster, Multiple, Booklet and Label tabs. A press writes the `handling` field, which `draft_from_fields`
/// applies through the draft's `set_handling`; every tab but Size is off while an area is chosen.
fn handling_tabs(d: &PrintDraft) -> Param {
    let area = d.which == Which::Area;
    let tabs = [
        (Handling::Size, lbl(tl!("Size"))),
        (Handling::Poster, lbl(tl!("Poster"))),
        (Handling::Multiple, lbl(tl!("Multiple"))),
        (Handling::Booklet, lbl(tl!("Booklet"))),
        (Handling::Label, lbl(tl!("Label"))),
    ];
    let name = lbl(tl!("Page Sizing & Handling"));
    Param::custom("handling", name.clone(), move |ui, fields, _| {
        let now = fields.text("handling").unwrap_or("size").to_owned();
        let entries: Vec<Entry<String>> =
            tabs.iter().map(|(h, text)| Entry::new(id_of(&HANDLING, *h).to_owned(), text.clone()).enabled(!area || *h == Handling::Size)).collect();
        let shown = Segmented::new(name.clone(), Bind::given(now.clone()), &entries).show(ui);
        if let Some(picked) = shown.value().cloned()
            && picked != now
        {
            fields.set("handling", picked);
        }
        shown.response
    })
    .full_width()
}

/// The dialog's sections for this draft. `has_area` offers the selected area; `no_printers` says the spooler listed
/// none.
pub(super) fn build(d: &PrintDraft, sizes: &[(f64, f64)], units: Unit, has_area: bool, no_printers: bool) -> Vec<PrintSection> {
    let mut sections = vec![paper_section(d, sizes, units, no_printers)];
    if d.show_driver_options
        && let Some(section) = driver_section(d)
    {
        sections.push(section);
    }
    sections.push(pages_section(d, sizes.len(), units, has_area));
    sections.push(templates_section(d, sizes));
    sections.push(sizing_section(d));
    sections.push(own_rules_section(d, sizes));
    sections.push(PrintSection::new(lbl(tl!("Comments & Forms")), vec![content_row(d)]));
    sections.push(advanced_section(d));
    sections
}

fn content_row(d: &PrintDraft) -> Param {
    let opts = options(
        &CONTENT,
        vec![
            (Content::Document, lbl(tl!("Document"))),
            (Content::DocumentAndMarkups, lbl(tl!("Document and markups"))),
            (Content::DocumentAndStamps, lbl(tl!("Document and stamps"))),
            (Content::FormFieldsOnly, lbl(tl!("Form fields only"))),
        ],
    );
    choice("content", lbl(tl!("Comments & Forms")), opts, id_of(&CONTENT, d.content))
}

fn paper_section(d: &PrintDraft, sizes: &[(f64, f64)], units: Unit, no_printers: bool) -> PrintSection {
    let detecting = d.papers_loading();
    // Each paper is keyed by its name, which no two papers share: a list that changes under the
    // dialog (a printer's own sizes arriving) leaves a pick on the paper it named.
    let mut papers: Vec<(String, Label)> = d.papers.iter().map(|(name, _)| (name.clone(), lbl(tl!(name)))).collect();
    // The line between the standard sizes and the custom ones falls before the first custom size.
    let mut separator = papers.len();
    papers.extend(d.custom_papers.iter().map(|p| (p.name.clone(), lbl(format!("{} ({})", p.name, units.size(p.width, p.height))))));
    if detecting {
        papers.insert(0, ("detecting".to_owned(), lbl(tl!("Detecting paper…"))));
        separator += 1;
    }
    let mut paper = Param::new("paper", row_label(tl!("Paper:")), ParamKind::choice(papers, Some(d.paper_name())));
    if !d.custom_papers.is_empty() {
        paper = paper.separated_at(separator);
    }
    if detecting {
        paper = paper.disabled_option("detecting", lbl(tl!("The printer's paper sizes are still being read")));
    }
    let browser = d.printer.as_deref() == Some(crate::web_print::BROWSER_PRINTER);
    let has_printer = d.printer.is_some() && !browser;
    let page_setup_tip = if spool::HAS_PRINTER_PREFERENCES {
        tl!("Selects paper size and orientation from the printer driver. For paper tray, print quality or other driver defaults, use Properties…")
    } else {
        tl!("Page setup dialog is not available on this system.")
    };
    let mut buttons = vec![("custom".to_owned(), lbl(tl!("Custom…")), true, Some(lbl(tl!("Add a paper size of your own to the list"))))];
    if d.paper_is_custom() {
        buttons.push(("paper.remove".to_owned(), lbl(tl!("Remove")), true, Some(lbl(tl!("Take this paper size off the list")))));
    }
    buttons.push(("paper.setup".to_owned(), lbl(tl!("Page Setup…")), has_printer && spool::HAS_PRINTER_PREFERENCES, Some(lbl(page_setup_tip))));
    let source = sizes.get(d.current_page).copied();
    if let Some(source) = source {
        buttons.push(("paper.match".to_owned(), lbl(tl!("Match page at 100%")), d.matching_paper(source).is_some(), None));
    }
    let mut params = vec![paper, button_row("paper_actions", Label::default(), buttons)];
    // Acrobat's switch: each page prints on the paper its own size names, so a document of mixed
    // sizes reaches the right tray page by page. A custom paper made for a size is found by it.
    // The switch stays off without a printer whose papers are known: nothing names the tray then.
    params.push(check("paper_by_page", lbl(tl!("Choose paper source by PDF page size")), d.paper_by_page).tooltip(lbl(tl!(
        "Prints each page on the paper of its own size, as Acrobat does: pages of another size go to another tray"
    ))));

    let sides = (0.0, crate::print_paper::MAX_SIDE * units.per_point());
    let kind = unit_kind(units);
    let decimals = units.decimals() as u32;
    params.push(Param::new("custom_name", lbl(tl!("Name")), ParamKind::text(String::new())).visible_when("custom_open", true));
    params.push(number("custom_width", lbl(tl!("Width")), sides, 0.0, units.speed(), decimals, kind).visible_when("custom_open", true));
    params.push(number("custom_height", lbl(tl!("Height")), sides, 0.0, units.speed(), decimals, kind).visible_when("custom_open", true));
    let accepted = typed_custom_paper(d, units).is_some();
    params.push(
        button_row(
            "custom_buttons",
            Label::default(),
            vec![("custom.add".to_owned(), lbl(tl!("Add")), accepted, None), ("custom.cancel".to_owned(), lbl(tl!("Cancel")), true, None)],
        )
        .visible_when("custom_open", true),
    );

    if let Some(source) = source {
        params.push(note("note.pdf_page", crate::i18n::fmt(tl!("PDF page: {size}"), &[("size", &units.size(source.0, source.1))])));
    }
    // Windows says which drivers can't print two-sided as they're asked; they keep their own setting.
    if d.printer_two_sided() == Some(false) {
        params.push(note(
            "note.duplex",
            tl!("This printer's driver doesn't take two-sided settings from other programs, so its own setting applies. Change it in Properties…"),
        ));
    }
    if let Some(e) = &d.driver_error {
        params.push(note("note.error", crate::i18n::fmt(tl!("Couldn't open the printer's preferences: {e}"), &[("e", e)])));
    }
    // The spooler answered with no printer at all (#160): say so, rather than leaving Save as PDF looking like the only
    // thing PdfCraft can do.
    if no_printers {
        params.push(note(
            "note.no_printers",
            tl!("No printers were found. Check that the printer is installed and the print spooler is running, then open Print again."),
        ));
    }
    PrintSection::new(lbl(tl!("Paper")), params).untitled()
}

/// The paper the custom row has typed, when the paper list would take it.
pub(super) fn typed_custom_paper(d: &PrintDraft, units: Unit) -> Option<CustomPaper> {
    let (name, width, height) = d.custom_new.as_ref()?;
    let side = |s: &str| s.trim().replace(',', ".").parse::<f64>().ok().map(|v| v / units.per_point());
    CustomPaper::new(name, side(width)?, side(height)?)
}

/// Printer properties: the driver's options grouped as the driver groups them, as their own section while Properties…
/// is open. `None` while the driver's options have not been asked for.
fn driver_section(d: &PrintDraft) -> Option<PrintSection> {
    let title = lbl(tl!("Printer properties"));
    let loading = d.driver_options.is_none() && d.driver_options_loading.is_some();
    let section = |params: Vec<Param>| {
        PrintSection::new(title.clone(), params).button("driver.done", lbl(tl!("Done")), true).button(
            "driver.reset",
            lbl(tl!("Reset to printer defaults")),
            !d.driver_choices.is_empty(),
        )
    };
    if loading {
        return Some(section(vec![note("note.driver_loading", tl!("Reading the printer's settings…"))]));
    }
    let (_, driver) = d.driver_options.as_ref()?;
    if driver.is_empty() {
        return Some(section(vec![note("note.driver_none", tl!("This printer offers no settings of its own."))]));
    }
    let mut params = Vec::new();
    for chunk in driver.chunk_by(|a, b| a.group == b.group) {
        let group = chunk.first().map_or("", |o| o.group.as_str());
        if !group.is_empty() {
            // Option and group names are the driver's own text.
            params.push(Param::section(lbl(group)));
        }
        for o in chunk {
            let current = d.driver_choices.get(&o.key).unwrap_or(&o.default);
            let opts = o.choices.iter().map(|(k, l)| (k.clone(), lbl(l))).collect();
            params.push(choice(&driver_key(&o.key), lbl(&o.label), opts, current));
        }
    }
    Some(section(params))
}

/// The field key of a driver option.
fn driver_key(option: &str) -> String {
    format!("driver.{option}")
}

fn pages_section(d: &PrintDraft, count: usize, units: Unit, has_area: bool) -> PrintSection {
    let mut which = vec![(Which::All, lbl(tl!("All"))), (Which::Current, lbl(tl!("Current page"))), (Which::Range, lbl(tl!("Pages")))];
    // Offered only when an area was chosen with Snapshot (its menu's Print area…).
    if let (true, Some((page, a))) = (has_area, d.area) {
        let text = crate::i18n::fmt(
            tl!("Selected area (page {page}, {size})"),
            &[("page", &(page + 1).to_string()), ("size", &units.size(a[2] - a[0], a[3] - a[1]))],
        );
        which.push((Which::Area, lbl(text)));
    }
    // Offered only when pages were picked before the dialog opened.
    if !d.selected.is_empty() {
        which.push((Which::Selected, lbl(format!("{} ({})", tl!("Selected pages"), d.selected.len()))));
    }
    let subset = options(
        &SUBSET,
        vec![(Subset::All, lbl(tl!("All pages in range"))), (Subset::Odd, lbl(tl!("Odd pages only"))), (Subset::Even, lbl(tl!("Even pages only")))],
    );
    PrintSection::new(
        lbl(tl!("Pages to Print")),
        vec![
            radio("which", lbl(tl!("Pages to Print")), options(&WHICH, which), id_of(&WHICH, d.which)),
            // Typed text, not a from-to range: it reads page labels ("iii", "1-4").
            Param::new("range", lbl(tl!("Pages")), ParamKind::text(d.range.clone())).hint(lbl(format!("1-{count}"))).enabled_when("which", "range"),
            // The pages picked on a grid of them, as Organize shows the document: Acrobat's way of choosing pages by
            // sight rather than by their numbers.
            button_row(
                "more_settings",
                Label::default(),
                vec![(
                    "print.more_settings".to_owned(),
                    lbl(tl!("More Settings…")),
                    true,
                    Some(lbl(tl!("Pick the pages this job prints on a grid of them, as Organize shows the document"))),
                )],
            ),
            choice("subset", row_label(tl!("More options:")), subset, id_of(&SUBSET, d.subset)),
            check("reverse", lbl(tl!("Reverse pages")), d.reverse),
        ],
    )
}

/// The remembered settings (#8554 (e)): the saved presets, the one picked, and the one being saved
/// or changed with its rules — a page range with a paper, an orientation, a sizing mode and
/// colour. Acrobat calls the same list of named settings the dialog's "Preset".
pub(super) fn templates_section(d: &PrintDraft, sizes: &[(f64, f64)]) -> PrintSection {
    const BASE: &str = "base";
    let mut names: Vec<(String, Label)> = vec![(BASE.into(), lbl(tl!("This job's settings")))];
    names.extend(d.presets.iter().map(|p| (p.name.clone(), lbl(&p.name))));
    let picked = d.preset_pick.clone().unwrap_or_else(|| BASE.into());
    // The preset on the list whose rules the rows below show.
    let shown = d.preset_draft.as_ref().map(|p| p.name.clone()).unwrap_or_default();
    let mut params = vec![
        choice("preset", row_label(tl!("Preset:")), names, &picked),
        button_row(
            "preset_actions",
            Label::default(),
            vec![
                ("preset.use".to_owned(), lbl(tl!("Apply")), picked != BASE, Some(lbl(tl!("Take this preset's paper, sizing and colour")))),
                ("preset.remove".to_owned(), lbl(tl!("Remove")), picked != BASE, Some(lbl(tl!("Take this preset off the list")))),
                ("preset.export".to_owned(), lbl(tl!("Export…")), picked != BASE, Some(lbl(tl!("Write this preset to a file to use it elsewhere")))),
                ("preset.import".to_owned(), lbl(tl!("Import…")), true, Some(lbl(tl!("Read a preset file saved on another computer")))),
                ("preset.new".to_owned(), lbl(tl!("Save as preset…")), true, Some(lbl(tl!("Save this dialog's choices and rules under a name")))),
            ],
        ),
    ];
    if let Some(pd) = &d.preset_draft {
        params.push(Param::new("preset_name", row_label(tl!("Name:")), ParamKind::text(pd.name.clone())).hint(lbl(tl!("Quarterly report"))));
        params.push(note("note.preset_base", tl!("The preset's base is this dialog's Paper, sizing, orientation, Two-sided and Comments & Forms.")));
        if d.presets.iter().any(|p| p.name == shown) {
            let keeps = tl!("Saving keeps the name \"{shown}\" and replaces the preset.");
            params.push(note("note.preset_changed", crate::i18n::fmt(keeps, &[("shown", &shown)])));
        }
        if !pd.rules.is_empty() {
            params.push(Param::section(tl!("Pages printed differently")));
        }
        for (i, rule) in pd.rules.iter().enumerate() {
            let id = |key: &str| format!("rule{i}.{key}");
            params.push(Param::new(id("pages"), row_label(tl!("Pages:")), ParamKind::text(rule.pages.clone())).hint(lbl(tl!("2-3"))));
            let mut papers: Vec<(String, Label)> = vec![(BASE.into(), lbl(tl!("As the preset")))];
            papers.extend(d.papers.iter().map(|(name, _)| (name.clone(), lbl(tl!(name)))));
            papers.extend(d.custom_papers.iter().map(|p| (p.name.clone(), lbl(&p.name))));
            params.push(choice(&id("paper"), row_label(tl!("Paper:")), papers, &rule.paper));
            let orientations = [
                (BASE.to_owned(), lbl(tl!("As the preset"))),
                ("auto".to_owned(), lbl(tl!("Auto"))),
                ("portrait".to_owned(), lbl(tl!("Portrait"))),
                ("landscape".to_owned(), lbl(tl!("Landscape"))),
            ];
            params.push(choice(&id("orientation"), row_label(tl!("Orientation:")), orientations.to_vec(), &rule.orientation));
            let sizings = [
                (BASE.to_owned(), lbl(tl!("As the preset"))),
                ("fit".to_owned(), lbl(tl!("Fit"))),
                ("actual".to_owned(), lbl(tl!("Actual size"))),
                ("shrink".to_owned(), lbl(tl!("Shrink oversized pages"))),
                ("custom".to_owned(), lbl(tl!("Custom scale"))),
            ];
            params.push(choice(&id("size"), row_label(tl!("Size:")), sizings.to_vec(), &rule.size));
            let range = (*CUSTOM_SCALE.start(), *CUSTOM_SCALE.end());
            let scale = number(&id("scale"), row_label(tl!("Scale:")), range, rule.scale, 1.0, 0, UnitKind::Percent);
            params.push(scale.enabled_when(id("size"), "custom"));
            let colors = [
                (BASE.to_owned(), lbl(tl!("As the preset"))),
                ("color".to_owned(), lbl(tl!("Colour"))),
                ("gray".to_owned(), lbl(tl!("Black and white"))),
            ];
            params.push(choice(&id("color"), row_label(tl!("Colour:")), colors.to_vec(), &rule.color));
        }
        params.push(button_row(
            "preset_rules",
            Label::default(),
            vec![
                ("preset.rule.add".to_owned(), lbl(tl!("Add a rule")), true, Some(lbl(tl!("Print some pages at another paper, size or colour")))),
                ("preset.rule.remove".to_owned(), lbl(tl!("Remove the last rule")), !pd.rules.is_empty(), None),
            ],
        ));
        // What the preset would print, read the way printing reads it: a range the document has
        // no page for is said here, before saving, and Save is off until it reads. A rule's page
        // that no page of the document has is left to this check rather than to the printer.
        let rules: Vec<print::PresetRule> = pd.rules.iter().filter_map(RuleDraft::to_rule).collect();
        let preset = d.preset_from_dialog(&pd.name, rules);
        let labels: Vec<String> = (1..=sizes.len()).map(|i| i.to_string()).collect();
        let whole = print::Settings { pages: (0..sizes.len()).collect(), ..print::Settings::default() };
        let reading = preset.apply_with_papers(&whole, sizes.len(), &labels, &d.papers_by_name());
        match &reading {
            Ok(parts) => {
                let jobs = parts.len().to_string();
                params.push(note(
                    "note.preset.jobs",
                    if parts.len() > 1 {
                        crate::i18n::fmt(tl!("This preset prints in {jobs} jobs, one after the other."), &[("jobs", &jobs)])
                    } else {
                        tl!("This preset prints in one job.").to_string()
                    },
                ));
            }
            Err(e) => params.push(note("note.preset.error", crate::i18n::fmt(tl!("This preset can't be printed: {e}"), &[("e", &e.to_string())]))),
        }
        // Named, and a rule range the document reads: Save waits for both.
        let named = !pd.name.trim().is_empty() && pd.name.chars().count() <= print::MAX_PRESET_NAME;
        params.push(button_row(
            "preset_save",
            Label::default(),
            vec![
                ("preset.save".to_owned(), lbl(tl!("Save")), named && reading.is_ok(), None),
                ("preset.cancel".to_owned(), lbl(tl!("Cancel")), true, None),
            ],
        ));
    }
    // Never folded: the name and rule rows a preset is edited with are added below the buttons,
    // and Save/Cancel close them again.
    PrintSection::new(lbl(tl!("Saved settings")), params)
}

/// The pages marked black and white: the page the preview shows first, then one button per page,
/// and the typed range — Acrobat's "Print pages in grayscale", page by page, chosen where the
/// preview is.
fn gray_pages_row(d: &PrintDraft, sizes: &[(f64, f64)]) -> Param {
    // Owned for the row's closure: the draft is what the print reads, not what the row keeps.
    let count = sizes.len();
    let marked: Vec<bool> = (0..count).map(|page| d.gray_page(page)).collect();
    let error = d.gray_error.clone();
    // The page the preview stands on: marking it is the press the preview cannot take itself.
    let previewed = d.previewed_page.min(count.saturating_sub(1));
    Param::custom("own.gray_pages", row_label(tl!("Black and white pages")), move |ui, fields, cx| {
        let before = fields.text("own.gray_pages.typed").unwrap_or_default().to_owned();
        let mut typed = before.clone();
        let mut last = None;
        Row::new().show(ui, |ui, _| {
            Text::new(tl!("Pages that print black and white:")).show(ui);
            last = Some(TextField::new(lbl(""), Bind::bound(&mut typed)).placeholder(lbl(tl!("1, 3-5"))).show(ui).response);
        });
        if typed != before {
            fields.set("own.gray_pages.typed", FieldValue::Text(typed));
            cx.request_action("rules.gray_typed");
        }
        // A range that reads to no page of the document is said here, where it was typed.
        if let Some(error) = &error {
            Text::new(lbl(error.as_str())).tone(Tone::Bad).show(ui);
        }
        // The page the preview shows, marked or given back in one press.
        Row::new().show(ui, |ui, _| {
            let text = if marked.get(previewed).copied().unwrap_or(false) {
                lbl(crate::i18n::fmt(tl!("Page {page}: back to colour"), &[("page", &(previewed + 1).to_string())]))
            } else {
                lbl(crate::i18n::fmt(tl!("Page {page}: black and white"), &[("page", &(previewed + 1).to_string())]))
            };
            let shown = Button::new(text).id_salt("gray-previewed").show(ui);
            if clicked(&shown) {
                cx.request_action(&format!("page.gray:{previewed}"));
            }
        });
        // Every page, a press each: marked pages say so, and a press gives the page its colour.
        for chunk in (0..count).collect::<Vec<_>>().chunks(24) {
            Row::new().show(ui, |ui, _| {
                for &page in chunk {
                    let label = (page + 1).to_string();
                    let text = lbl(if marked.get(page).copied().unwrap_or(false) { format!("{label} ●") } else { label });
                    let shown = Button::new(text).id_salt(("gray-page", page)).show(ui);
                    if clicked(&shown) {
                        cx.request_action(&format!("page.gray:{page}"));
                    }
                }
            });
        }
        last.map_or_else(|| ui.response(), |r| r)
    })
    .companions(["own.gray_pages.typed".to_string()])
    .full_width()
}

/// The pages that print differently from the dialog's base, this job's own: a typed range with
/// black and white, another paper, another size or scale — Acrobat's "Print pages in grayscale"
/// done page by page, shown where the dialog's choices are and applied without a preset.
pub(super) fn own_rules_section(d: &PrintDraft, sizes: &[(f64, f64)]) -> PrintSection {
    let mut params = vec![gray_pages_row(d, sizes), note(
        "note.own_rules",
        tl!("Pages that print apart from the rest: the range as Pages reads it, and the paper, size, colour or Print as that sets it apart. Add one row per range, so page 4 can print in colour while page 5 prints black and white."),
    )];
    for (i, rule) in d.rules.iter().enumerate() {
        let id = |key: &str| format!("own{i}.{key}");
        params.push(Param::new(id("pages"), row_label(tl!("Pages:")), ParamKind::text(rule.pages.clone())).hint(lbl(tl!("2-3"))));
        let mut papers: Vec<(String, Label)> = vec![("base".into(), lbl(tl!("As the dialog")))];
        papers.extend(d.papers.iter().map(|(name, _)| (name.clone(), lbl(tl!(name)))));
        papers.extend(d.custom_papers.iter().map(|p| (p.name.clone(), lbl(&p.name))));
        params.push(choice(&id("paper"), row_label(tl!("Paper:")), papers, &rule.paper));
        let sizings = [
            ("base".to_owned(), lbl(tl!("As the dialog"))),
            ("fit".to_owned(), lbl(tl!("Fit"))),
            ("actual".to_owned(), lbl(tl!("Actual size"))),
            ("shrink".to_owned(), lbl(tl!("Shrink oversized pages"))),
            ("custom".to_owned(), lbl(tl!("Custom scale"))),
        ];
        params.push(choice(&id("size"), row_label(tl!("Size:")), sizings.to_vec(), &rule.size));
        let range = (*CUSTOM_SCALE.start(), *CUSTOM_SCALE.end());
        let scale = number(&id("scale"), row_label(tl!("Scale:")), range, rule.scale, 1.0, 0, UnitKind::Percent);
        params.push(scale.enabled_when(id("size"), "custom"));
        let colors = [
            ("base".to_owned(), lbl(tl!("As the dialog"))),
            ("color".to_owned(), lbl(tl!("Colour"))),
            ("gray".to_owned(), lbl(tl!("Black and white"))),
        ];
        params.push(choice(&id("color"), row_label(tl!("Colour:")), colors.to_vec(), &rule.color));
        // Print as image for this range alone: a CAD sheet's tables are the case, where the
        // printer drops the text of a page the rest of the document prints as text.
        let contents = [
            ("base".to_owned(), lbl(tl!("As the dialog"))),
            ("vector".to_owned(), lbl(tl!("As text"))),
            ("image".to_owned(), lbl(tl!("As an image"))),
        ];
        params.push(choice(&id("content"), row_label(tl!("Print as:")), contents.to_vec(), &rule.content));
        // A row is taken away by its own button: "Remove the last" cannot take back the second of
        // three, which is the one a mistyped range is.
        let remove = if rule.pages.trim().is_empty() {
            tl!("Remove this range").to_string()
        } else {
            crate::i18n::fmt(tl!("Remove {pages}"), &[("pages", rule.pages.trim())])
        };
        // A row's own Remove. craft's id salt is a copyable value, so a row index cannot be one;
        // the index rides in the action instead, which is a String the dialog reads back. The
        // button's salt is therefore the same in every row, and the row's `own{i}` key keeps the
        // two apart.
        let at = i;
        params.push(
            Param::custom(id("remove"), Label::default(), move |ui, _, cx| {
                Row::new().show(ui, |ui, _| {
                    let shown = Button::new(lbl(remove.clone())).id_salt("rule.remove.row").show(ui);
                    if clicked(&shown) {
                        cx.request_action(format!("rule.remove.{at}"));
                    }
                });
                ui.response()
            })
            .full_width(),
        );
    }
    params.push(button_row(
        "own_rules",
        Label::default(),
        vec![
            (
                "rules.add".to_owned(),
                lbl(tl!("Print some pages differently…")),
                true,
                Some(lbl(tl!("Another range with its own colour, paper, size or Print as"))),
            ),
            (
                "rules.remove".to_owned(),
                lbl(tl!("Remove the last")),
                !d.rules.is_empty(),
                Some(lbl(tl!("The row above the buttons"))),
            ),
        ],
    ));
    // What the rows would print, read the way printing reads it: a range the document has no page
    // for is said here, before Print, and so is how many jobs the print makes.
    let rules: Vec<print::PresetRule> =
        d.rules.iter().filter(|r| !r.pages.trim().is_empty()).filter_map(RuleDraft::to_rule).collect();
    if !rules.is_empty() {
        let labels: Vec<String> = (1..=sizes.len()).map(|i| i.to_string()).collect();
        let whole = print::Settings { pages: (0..labels.len()).collect(), ..print::Settings::default() };
        let job = print::Preset { rules, ..print::Preset::default() };
        match job.apply_with_papers(&whole, labels.len(), &labels, &d.papers_by_name()) {
            Ok(parts) => {
                let jobs = parts.len().to_string();
                params.push(note(
                    "note.own_rules_parts",
                    if parts.len() > 1 {
                        crate::i18n::fmt(tl!("These pages print in {jobs} jobs, one after the other."), &[("jobs", &jobs)])
                    } else {
                        tl!("These pages print in one job with the rest.").to_string()
                    },
                ));
            }
            Err(e) => {
                let said = e.said(&crate::i18n::words);
                params.push(note("note.own_rules_error", crate::i18n::fmt(tl!("These pages can't be printed: {e}"), &[("e", &said)])));
            }
        }
    }
    // No range prints differently in a job that has none: the rows fold, and the section opens by
    // itself as soon as a range is added, which is what its button does.
    PrintSection::new(lbl(tl!("Pages printed differently")), params).folded(!d.rules.is_empty())
}

fn sizing_section(d: &PrintDraft) -> PrintSection {
    let on = |tab: &'static str| move |p: Param| p.visible_when("handling", tab);
    let (size, poster, multiple, booklet, label) = (on("size"), on("poster"), on("multiple"), on("booklet"), on("label"));
    let mut params = vec![handling_tabs(d)];

    let sizing = vec![
        ("fit".to_owned(), lbl(tl!("Fit"))),
        ("actual".to_owned(), lbl(tl!("Actual size"))),
        ("shrink".to_owned(), lbl(tl!("Shrink oversized pages"))),
        ("custom".to_owned(), row_label(tl!("Custom scale:"))),
    ];
    params.push(size(radio("size", lbl(tl!("Size")), sizing, print::names::size_mode(d.size))));
    // The dialog's field takes a (low, high) pair; `CUSTOM_SCALE` is the range both rows share.
    let scale = (*CUSTOM_SCALE.start(), *CUSTOM_SCALE.end());
    params.push(size(
        number("custom_scale", lbl(tl!("Custom scale")), scale, d.custom_scale, 1.0, 0, UnitKind::Percent).enabled_when("size", "custom"),
    ));

    params.push(label(note(
        "note.label",
        tl!("Cuts each page to its printed area, turns it upright and fits it to the sheet without stretching. One label per sheet."),
    )));
    params.push(label(check("label_flip", lbl(tl!("Turn upside down (180°)")), d.label_flip)));

    params.push(poster(number("poster_scale", row_label(tl!("Tile scale:")), (10.0, 1000.0), d.poster_scale, 1.0, 0, UnitKind::Percent)));
    params.push(poster(number("overlap", row_label(tl!("Overlap:")), (0.0, 144.0), d.overlap, 1.0, 0, UnitKind::Points)));
    params.push(poster(check("cut_marks", lbl(tl!("Cut marks")), d.cut_marks)));

    let mut per_sheet: Vec<(String, Label)> = PER_SHEET.iter().map(|n| (n.to_string(), lbl(n.to_string()))).collect();
    per_sheet.push((CUSTOM_GRID.to_owned(), lbl(tl!("Custom"))));
    let per = if d.custom_grid { CUSTOM_GRID.to_owned() } else { d.per_sheet.to_string() };
    params.push(multiple(choice("per_sheet", row_label(tl!("Pages per sheet:")), per_sheet, &per)));
    let grid = (1.0, print::MAX_GRID as f64);
    params.push(multiple(number("cols", lbl(tl!("Columns")), grid, d.cols as f64, 1.0, 0, UnitKind::Columns)).visible_when("per_sheet", CUSTOM_GRID));
    params.push(multiple(number("rows", lbl(tl!("Rows")), grid, d.rows as f64, 1.0, 0, UnitKind::Columns)).visible_when("per_sheet", CUSTOM_GRID));
    let order = options(
        &ORDER,
        vec![
            (PageOrder::Horizontal, lbl(tl!("Horizontal"))),
            (PageOrder::HorizontalReversed, lbl(tl!("Horizontal reversed"))),
            (PageOrder::Vertical, lbl(tl!("Vertical"))),
            (PageOrder::VerticalReversed, lbl(tl!("Vertical reversed"))),
            (PageOrder::CutStack, lbl(tl!("Cut and stack"))),
        ],
    );
    params.push(multiple(choice("order", row_label(tl!("Page order:")), order, id_of(&ORDER, d.order))));
    params.push(multiple(check("border", lbl(tl!("Print page border")), d.border)));
    params.push(multiple(check("auto_rotate", lbl(tl!("Auto-rotate pages")), d.auto_rotate)));
    params.push(
        multiple(note(
            "note.cut_stack",
            tl!("Print single-sided. Keep the sheets in order, cut at the marks, then stack the piles left to right, top to bottom."),
        ))
        .visible_when("order", "cut_stack"),
    );

    let subset = options(
        &BOOKLET,
        vec![
            (BookletSubset::BothSides, lbl(tl!("Both sides"))),
            (BookletSubset::FrontOnly, lbl(tl!("Front side only"))),
            (BookletSubset::BackOnly, lbl(tl!("Back side only"))),
        ],
    );
    params.push(booklet(choice("booklet_subset", row_label(tl!("Booklet subset:")), subset, id_of(&BOOKLET, d.booklet_subset))));
    let binding = options(&BINDING, vec![(Binding::Left, lbl(tl!("Left"))), (Binding::Right, lbl(tl!("Right")))]);
    params.push(booklet(choice("binding", row_label(tl!("Binding:")), binding, id_of(&BINDING, d.binding))));
    params.push(booklet(
        number("creep", row_label(tl!("Creep:")), (0.0, print::MAX_CREEP), d.creep, 0.05, 2, UnitKind::Points).tooltip(lbl(tl!(
            "Moves each sheet's pages toward the fold by this much more than the sheet outside it, so the margins match once the booklet is folded and trimmed."
        ))),
    ));

    let orientation = options(
        &ORIENTATION,
        vec![
            (Orientation::Auto, lbl(tl!("Auto portrait/landscape"))),
            (Orientation::Portrait, lbl(tl!("Portrait"))),
            (Orientation::Landscape, lbl(tl!("Landscape"))),
        ],
    );
    params.push(radio("orientation", row_label(tl!("Orientation:")), orientation, id_of(&ORIENTATION, d.orientation)));
    PrintSection::new(lbl(tl!("Page Sizing & Handling")), params)
}

fn advanced_section(d: &PrintDraft) -> PrintSection {
    let dpi: Vec<(String, Label)> = IMAGE_DPI.iter().map(|v| ((*v as u32).to_string(), lbl(format!("{} dpi", *v as u32)))).collect();
    PrintSection::new(
        lbl(tl!("Advanced")),
        vec![
            check("as_image", lbl(tl!("Print as image")), d.as_image),
            choice("dpi", row_label(tl!("Resolution:")), dpi, &(d.dpi.round() as u32).to_string()).enabled_when("as_image", true),
            note(
                "note.image",
                tl!("Use it when a printer skips text, shading or transparency. The print is no longer searchable text; with Print in grayscale, the pictures are grey."),
            ),
        ],
    )
    .folded(d.as_image)
}

/// The Templates rows' values, read into the preset draft being edited (#8554 (e)).
fn preset_fields(d: &PrintDraft, f: &mut DialogFields) {
    let Some(pd) = &d.preset_draft else { return };
    f.set("preset_name", pd.name.clone());
    for (i, rule) in pd.rules.iter().enumerate() {
        let id = |key: &str| format!("rule{i}.{key}");
        f.set(&id("pages"), rule.pages.clone());
        f.set(&id("paper"), rule.paper.clone());
        f.set(&id("orientation"), rule.orientation.clone());
        f.set(&id("size"), rule.size.clone());
        f.set(&id("scale"), rule.scale);
        f.set(&id("color"), rule.color.clone());
    }
}

/// The values of every row the draft decides.
pub(super) fn fields_from_draft(d: &PrintDraft) -> DialogFields {
    let mut f = DialogFields::new();
    f.set("which", id_of(&WHICH, d.which));
    f.set("range", d.range.clone());
    f.set("subset", id_of(&SUBSET, d.subset));
    f.set("reverse", d.reverse);
    f.set("handling", id_of(&HANDLING, d.handling));
    f.set("size", print::names::size_mode(d.size));
    f.set("custom_scale", d.custom_scale);
    f.set("per_sheet", if d.custom_grid { CUSTOM_GRID.to_owned() } else { d.per_sheet.to_string() });
    f.set("cols", d.cols as f64);
    f.set("rows", d.rows as f64);
    f.set("order", id_of(&ORDER, d.order));
    f.set("border", d.border);
    f.set("auto_rotate", d.auto_rotate);
    f.set("booklet_subset", id_of(&BOOKLET, d.booklet_subset));
    f.set("binding", id_of(&BINDING, d.binding));
    f.set("creep", d.creep);
    f.set("poster_scale", d.poster_scale);
    f.set("overlap", d.overlap);
    f.set("cut_marks", d.cut_marks);
    f.set("label_flip", d.label_flip);
    f.set("orientation", id_of(&ORIENTATION, d.orientation));
    f.set("content", id_of(&CONTENT, d.content));
    f.set("as_image", d.as_image);
    f.set("dpi", (d.dpi.round() as u32).to_string());
    f.set("paper", d.paper_name());
    f.set("custom_open", d.custom_new.is_some());
    f.set("preset", d.preset_pick.clone().unwrap_or_else(|| "base".into()));
    f.set("paper_by_page", d.paper_by_page);
    // The row holds the typed pages itself; the draft's copy is only what it is about to read.
    if let Some(typed) = d.gray_typed.clone() {
        f.set("own.gray_pages.typed", typed);
    }
    for (i, rule) in d.rules.iter().enumerate() {
        f.set(format!("own{i}.pages"), rule.pages.clone());
        f.set(format!("own{i}.paper"), rule.paper.clone());
        f.set(format!("own{i}.size"), rule.size.clone());
        f.set(format!("own{i}.scale"), rule.scale);
        f.set(format!("own{i}.color"), rule.color.clone());
    }
    preset_fields(d, &mut f);
    if let Some((name, width, height)) = &d.custom_new {
        let typed = |s: &str| s.trim().parse::<f64>().unwrap_or(0.0);
        f.set("custom_name", name.clone());
        f.set("custom_width", typed(width));
        f.set("custom_height", typed(height));
    }
    if let Some((_, options)) = &d.driver_options {
        for o in options {
            f.set(driver_key(&o.key), d.driver_choices.get(&o.key).unwrap_or(&o.default).clone());
        }
    }
    f
}

/// Applies the rows the user edited to the draft. `edited` is the keys an edit changed since the last pass: a row nobody
/// touched leaves the draft alone, so what the app sets on the draft between passes is not overwritten by the fields'
/// older values.
#[allow(clippy::cognitive_complexity)]
pub(super) fn draft_from_fields(d: &mut PrintDraft, f: &DialogFields, edited: &[String]) {
    if let Some(pd) = d.preset_draft.take() {
        d.preset_draft = Some(edited_preset(pd, f, edited));
    }
    // The Templates row: picking a preset opens its rules for reading and changing; going back to
    // the job's own settings closes them.
    if edited.iter().any(|e| e == "preset")
        && let Some(picked) = f.text("preset")
    {
        let picked = picked.to_owned();
        d.preset_pick = (picked != "base").then_some(picked);
        // Read out first: applying a preset changes the draft the lookup borrowed.
        let chosen = d.preset_pick.as_deref().and_then(|n| d.preset(n)).cloned();
        match chosen {
            Some(preset) => {
                let rules = preset.rules.iter().map(RuleDraft::from_rule).collect();
                // Picking a preset changes what printing does with it (its rules split the print),
                // so its base groups become the dialog's too, as Apply does after edits.
                d.preset_draft = Some(PresetDraft { original: Some(preset.name.clone()), name: preset.name.clone(), rules });
                d.apply_preset(&preset);
            }
            None => d.preset_draft = None,
        }
    }
    let on = |key: &str| edited.iter().any(|e| e == key);
    let text = |key: &str| f.text(key);
    let num = |key: &str| f.number(key).filter(|n| n.is_finite());
    if on("which")
        && let Some(which) = text("which").and_then(|t| value_of(&WHICH, t))
    {
        // Leaving Label this way gives back the paper it replaced, as its tabs do.
        if which == Which::Area && d.which != Which::Area {
            d.set_handling(Handling::Size);
        }
        d.which = which;
    }
    if on("range")
        && let Some(range) = text("range")
    {
        d.range = range.to_owned();
        // Typing in the range picks it.
        d.which = Which::Range;
    }
    if on("subset")
        && let Some(v) = text("subset").and_then(|t| value_of(&SUBSET, t))
    {
        d.subset = v;
    }
    if on("reverse")
        && let Some(v) = f.bool("reverse")
    {
        d.reverse = v;
    }
    if on("handling")
        && let Some(h) = text("handling").and_then(handling_from_id)
        && h != d.handling
    {
        d.set_handling(h);
    }
    if on("paper_by_page")
        && let Some(v) = f.bool("paper_by_page")
    {
        d.paper_by_page = v;
    }
    // The row files its own key when its companion — the typed pages — changes.
    if (on("own.gray_pages") || on("own.gray_pages.typed"))
        && let Some(v) = text("own.gray_pages.typed")
    {
        d.gray_typed = (!v.trim().is_empty()).then(|| v.trim().to_owned());
    }
    // The job's own rules: each row's fields under the rule's own prefix, read in place.
    for i in 0..d.rules.len() {
        let key = |k: &str| format!("own{i}.{k}");
        let rule = &mut d.rules[i];
        if on(&key("pages"))
            && let Some(v) = text(&key("pages"))
        {
            rule.pages = v.to_owned();
        }
        if on(&key("paper"))
            && let Some(v) = text(&key("paper"))
        {
            rule.paper = v.to_owned();
        }
        if on(&key("size"))
            && let Some(v) = text(&key("size"))
        {
            rule.size = v.to_owned();
        }
        if on(&key("scale"))
            && let Some(v) = num(&key("scale"))
        {
            rule.scale = v;
        }
        if on(&key("color"))
            && let Some(v) = text(&key("color"))
        {
            rule.color = v.to_owned();
        }
    }
    if on("paper")
        && let Some(p) = text("paper").and_then(|t| d.paper_index(t))
        && p != d.paper
    {
        let before = d.paper;
        d.paper = p;
        d.paper_overridden = true;
        // Label stock gets the label layout (cut, turned upright, fitted).
        if p == print::LABEL_PAPER && d.which != Which::Area {
            d.paper_before_label = Some(before);
            d.handling = Handling::Label;
            d.sheet = 0;
        }
    }
    if on("custom_scale")
        && let Some(v) = num("custom_scale")
    {
        d.custom_scale = v;
    }
    if on("size")
        && let Some(mode) = text("size").and_then(|t| print::names::parse_size_mode(t, d.custom_scale))
    {
        d.size = mode;
    }
    if on("per_sheet")
        && let Some(t) = text("per_sheet")
    {
        if t == CUSTOM_GRID {
            d.custom_grid = true;
        } else if let Ok(n) = t.parse::<usize>() {
            d.custom_grid = false;
            d.per_sheet = n;
        }
    }
    let grid = |v: f64| (v.round().max(1.0) as usize).min(print::MAX_GRID);
    if on("cols")
        && let Some(v) = num("cols")
    {
        d.cols = grid(v);
    }
    if on("rows")
        && let Some(v) = num("rows")
    {
        d.rows = grid(v);
    }
    if on("order")
        && let Some(v) = text("order").and_then(|t| value_of(&ORDER, t))
    {
        d.order = v;
    }
    if on("border")
        && let Some(v) = f.bool("border")
    {
        d.border = v;
    }
    if on("auto_rotate")
        && let Some(v) = f.bool("auto_rotate")
    {
        d.auto_rotate = v;
    }
    if on("booklet_subset")
        && let Some(v) = text("booklet_subset").and_then(|t| value_of(&BOOKLET, t))
    {
        d.booklet_subset = v;
    }
    if on("binding")
        && let Some(v) = text("binding").and_then(|t| value_of(&BINDING, t))
    {
        d.binding = v;
    }
    if on("creep")
        && let Some(v) = num("creep")
    {
        d.creep = v.clamp(0.0, print::MAX_CREEP);
    }
    if on("poster_scale")
        && let Some(v) = num("poster_scale")
    {
        d.poster_scale = v;
    }
    if on("overlap")
        && let Some(v) = num("overlap")
    {
        d.overlap = v;
    }
    if on("cut_marks")
        && let Some(v) = f.bool("cut_marks")
    {
        d.cut_marks = v;
    }
    if on("label_flip")
        && let Some(v) = f.bool("label_flip")
    {
        d.label_flip = v;
    }
    if on("orientation")
        && let Some(v) = text("orientation").and_then(|t| value_of(&ORIENTATION, t))
    {
        d.orientation = v;
    }
    if on("content")
        && let Some(v) = text("content").and_then(|t| value_of(&CONTENT, t))
    {
        d.content = v;
    }
    if on("as_image")
        && let Some(v) = f.bool("as_image")
    {
        d.as_image = v;
    }
    if on("dpi")
        && let Some(v) = text("dpi").and_then(|t| t.parse::<f64>().ok()).filter(|v| IMAGE_DPI.contains(v))
    {
        d.dpi = v;
    }
    if let Some((name, width, height)) = d.custom_new.as_mut() {
        let typed = |n: f64| if n > 0.0 { n.to_string() } else { String::new() };
        if on("custom_name")
            && let Some(t) = text("custom_name")
        {
            *name = t.to_owned();
        }
        if on("custom_width")
            && let Some(v) = num("custom_width")
        {
            *width = typed(v);
        }
        if on("custom_height")
            && let Some(v) = num("custom_height")
        {
            *height = typed(v);
        }
    }
    // Only the choices away from the printer's defaults are kept, and sent with the job.
    if let Some((_, options)) = &d.driver_options {
        for o in options {
            let key = driver_key(&o.key);
            if !on(&key) {
                continue;
            }
            match text(&key) {
                Some(pick) if pick != o.default => {
                    d.driver_choices.insert(o.key.clone(), pick.to_owned());
                }
                Some(_) => {
                    d.driver_choices.remove(&o.key);
                }
                None => {}
            }
        }
    }
}
