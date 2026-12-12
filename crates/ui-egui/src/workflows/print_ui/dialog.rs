//! Opening the Print dialog and running it each pass: the draft is the model, `HostedPrint` is the dialog over it.

use std::cell::Cell;

#[cfg(target_arch = "wasm32")]
use craft::host::WriteIntent;
use craft::pages::ui::{PageThumbnails, ThumbnailEvent};
use craft::print::ui::{Destination, DriverControls, Duplex as UiDuplex, HostedPrint, PrintLayout, Settings, State};
use craft::ui::contract::{Bind, Show as _, ShowContainer as _};
use craft::ui::dialog::{Dialog, DialogResult};
use craft::ui::display::Text;
use craft::ui::sections::{DialogRole, FooterButton};
use craft::ui::style::DataColor;
use craft_ui::patterns::form_dialogs::PagerStep;
use craft_ui::primitives::{ThumbnailOptions, Thumbnails};
use craft_ui::runtime::env::Label;
use pdfcraft_engine::print::{self, spool};

use super::draft::{Handling, PrintDraft, Which};
use super::sheet::SheetInput;
use super::{PREVIEW_MAX_SIDE, PrintStart, body, default_printer, listed_printers, offered, offered_printers, sheet, still_looking};
use crate::PdfCraftApp;
use crate::canvas::pictures::{DocPages, PrintPage};

fn duplex_to_ui(duplex: Option<spool::Duplex>) -> Option<UiDuplex> {
    duplex.map(|d| match d {
        spool::Duplex::Off => UiDuplex::Off,
        spool::Duplex::LongEdge => UiDuplex::LongEdge,
        spool::Duplex::ShortEdge => UiDuplex::ShortEdge,
    })
}

fn duplex_from_ui(duplex: Option<UiDuplex>) -> Option<spool::Duplex> {
    duplex.map(|d| match d {
        UiDuplex::LongEdge => spool::Duplex::LongEdge,
        UiDuplex::ShortEdge => spool::Duplex::ShortEdge,
        // One-sided, and any mode the spooler has no name for, prints one-sided.
        _ => spool::Duplex::Off,
    })
}

/// The job settings the draft holds, as the dialog's `State` keeps them. A draft without a printer is Save as PDF, or
/// (`looking`) a printer not yet known.
fn settings_of(d: &PrintDraft, looking: bool) -> Settings {
    let mut s = Settings::default();
    s.copies = d.copies;
    s.collate = d.collate;
    s.grayscale = d.grayscale;
    s.duplex = duplex_to_ui(d.duplex);
    s.destination = match (&d.printer, looking) {
        (Some(p), _) => Destination::Printer(p.clone()),
        (None, true) => Destination::Printer(String::new()),
        (None, false) => Destination::File,
    };
    s
}

impl PdfCraftApp {
    /// Open the Print dialog, preselecting the default printer and reading papers in the background.
    pub fn open_print(&mut self) {
        let Some((i, id)) = self.active_ids() else { return };
        #[cfg(not(target_arch = "wasm32"))]
        let (printers, listening) = if self.printer_source.is_some() {
            // The list from the last time the dialog opened, until the fresh one arrives.
            let receiver = self.list_printers();
            (self.print_tasks.listed.clone(), Some(receiver))
        } else {
            (self.sync_listed(), None)
        };
        #[cfg(target_arch = "wasm32")]
        let printers = self.sync_listed();

        let current = self.views[i].current();
        let selected: Vec<usize> = self.views[i].selected.items.to_vec();
        let mut keep = std::mem::take(&mut self.print_draft);
        // Leaving Label gives back the paper it replaced (#3564), before the layout resets below.
        if keep.handling == Handling::Label {
            keep.set_handling(Handling::Size);
        }
        let default = default_printer(&keep, &printers);
        // The printer picked last time, Save as PDF included, while it is still listed (#3537).
        let picked = keep.printer_picked && offered(keep.printer.as_deref(), &printers);
        let printer = if picked { keep.printer.clone() } else { default };
        // A printer other than last time's brings back what it was last printed with (#2001);
        // the same one keeps this session's choices.
        let changed = printer != keep.printer;
        // Picked pages are what Print is for (Acrobat's "Selected pages"); without any, the whole document.
        let which = if selected.is_empty() { Which::All } else { Which::Selected };
        // Copies, pages, the layout with its own options and orientation are this job's, and start from the defaults
        // each time the dialog opens: ISO 32000-2 Table 147 initialises them per document when the print dialog opens
        // (NumCopies, "typically 1"; PrintPageRange). The choices that describe how this computer prints (two-sided,
        // grayscale, collate, sizing, Comments & forms, a booklet's binding) carry over, and are remembered across
        // restarts (#2001). Reverse pages starts over too, then takes the printer's own choice below.
        let fresh = PrintDraft::default();
        self.print_draft = PrintDraft {
            copies: fresh.copies,
            range: fresh.range,
            subset: fresh.subset,
            reverse: fresh.reverse,
            handling: fresh.handling,
            per_sheet: fresh.per_sheet,
            custom_grid: fresh.custom_grid,
            cols: fresh.cols,
            rows: fresh.rows,
            order: fresh.order,
            border: fresh.border,
            auto_rotate: fresh.auto_rotate,
            booklet_subset: fresh.booklet_subset,
            poster_scale: fresh.poster_scale,
            overlap: fresh.overlap,
            cut_marks: fresh.cut_marks,
            label_flip: fresh.label_flip,
            orientation: fresh.orientation,
            crops: Vec::new(),
            crop_pages: None,
            printer_picked: picked,
            units: self.units,
            printer: printer.clone(),
            current_page: current,
            sheet: 0,
            selected,
            which,
            area: None,
            custom_new: None,
            // A preset being made or changed is that opening's: the next one starts with the list
            // as it was left and no half-typed rows, while the picked preset (how this computer
            // prints) carries on.
            preset_draft: None,
            ..keep
        };
        // A preset no longer on the list (one removed, or a settings file that lost it) is not
        // picked: the row would name nothing and printing would quietly ignore it.
        if self.print_draft.preset_pick.as_deref().is_some_and(|n| self.print_draft.preset(n).is_none()) {
            self.print_draft.preset_pick = None;
        }
        if changed {
            self.print_draft.apply_setup();
        } else {
            // The pages' order is the printer's (it stacks them face up or down), so it comes
            // back with the printer even when the other choices are this session's.
            self.print_draft.apply_setup_reverse();
        }
        // A picked preset is how this computer prints that kind of job, so its base is what the
        // dialog opens with, as Apply laid it over the printer's own remembered choices before.
        if let Some(preset) = self.print_draft.preset_pick.as_deref().and_then(|n| self.print_draft.preset(n)).cloned() {
            self.print_draft.apply_preset(&preset);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(p) = printer {
            self.read_papers_in_background(p);
        }

        let mut state = State::default();
        state.printers = printers;
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(receiver) = listening {
            state.listen(receiver);
        }
        let looking = still_looking(&self.print_draft, state.discovering());
        state.settings = settings_of(&self.print_draft, looking);

        let Some((sizes, _)) = self.page_geometry(id) else { return };
        let fields = body::fields_from_draft(&self.print_draft);
        let no_printers = state.printers.is_empty() && !state.discovering();
        let sections = body::build(&self.print_draft, &sizes, self.units, self.print_draft.area.is_some(), no_printers);
        let mut dialog = HostedPrint::new(state, fields, sections).layout(PrintLayout::Document).held_ok();
        dialog.set_driver(DriverControls::Properties);
        // A long fleet: the printer list searches, Save as PDF stays at its end (production 0c39992c9).
        dialog.set_printer_search(true);
        // PLAN: assumed `dialogs::host::open<D: StackDialog>(app: &mut PdfCraftApp, dialog: D)` (pdf-dialogs-w4).
        crate::dialogs::host::open(self, dialog);
    }

    /// The printers the spooler lists right now, recorded as the last list.
    fn sync_listed(&mut self) -> Vec<craft::print::ui::Printer> {
        let list = listed_printers();
        self.record_listed(&list);
        offered_printers(&list)
    }

    /// The page sizes and labels of the document.
    fn page_geometry(&self, id: pdfcraft_engine::DocId) -> Option<(Vec<PageSize>, Vec<String>)> {
        let doc = self.session.get(id)?;
        let sizes = doc.info.pages.iter().map(|p| (f64::from(p.width), f64::from(p.height))).collect();
        let labels = doc.info.pages.iter().map(|p| p.label.clone()).collect();
        Some((sizes, labels))
    }

    /// Asks for a fresh printer list: the app's source reads it in the background, without one the spooler is asked now.
    /// A list already being read is the fresh one (the dialog's first pass asks too, as `State::refresh` refuses to
    /// while it discovers): reading again would replace the job that owns the dialog's receiver.
    fn refresh_printers(&mut self) {
        if self.dialogs.get::<HostedPrint>().is_some_and(|dialog| dialog.state().discovering()) {
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.printer_source.is_some() {
            let receiver = self.list_printers();
            if let Some(dialog) = self.dialogs.get_mut::<HostedPrint>() {
                dialog.listen(receiver);
            }
            return;
        }
        let printers = self.sync_listed();
        if let Some(dialog) = self.dialogs.get_mut::<HostedPrint>() {
            dialog.state_mut().printers = printers;
        }
    }

    /// Runs the open Print dialog for this pass, in this order: the printer list asked for, the dialog's job settings
    /// and edited rows read into the draft, the printer change, the actions, the pager step, the label crops, the layout
    /// and the sheet, and last the held Print answered.
    ///
    /// Each request the dialog holds (`take_edited`, `take_action`, `take_preview_step`, `take_ok`) is returned once,
    /// so a second pass of the same frame applies none of them again.
    ///
    /// The actions (one namespace): `custom`, `custom.add`, `custom.cancel`, `paper.remove`, `paper.setup`,
    /// `paper.match`, `driver.done`, `driver.reset`; the panel's Properties… is `take_settings_clicked`. The row keys, as
    /// `set_json_field` and `fields_mut`
    /// take them: `which`, `range`, `subset`, `reverse`, `handling`, `per_sheet`, `as_image` and the others of
    /// `body::fields_from_draft`; the printer is `settings.destination`.
    pub(crate) fn print_pass(&mut self, ctx: &egui::Context) {
        let Some((_, id)) = self.active_ids() else {
            self.dialogs.cancel::<HostedPrint>(ctx);
            return;
        };
        let Some(dialog) = self.dialogs.get_mut::<HostedPrint>() else { return };
        let refresh = dialog.take_refresh();
        let settings = dialog.state().settings.clone();
        let chosen = dialog.take_printer_chosen();
        let edited = dialog.requests_mut().take_edited();
        let fields = dialog.fields_mut().clone();
        let action = dialog.take_action();
        // PLAN: assumed HostedPrint::take_settings_clicked(&mut self) -> bool (F-1)
        let settings_clicked = dialog.take_settings_clicked();
        let step = dialog.take_preview_step();
        let paper_px = dialog.take_paper_px();
        let ok = dialog.take_ok();
        let no_printers = dialog.state().printers.is_empty() && !dialog.state().discovering();
        if refresh {
            self.refresh_printers();
        }
        let Some((sizes, labels)) = self.page_geometry(id) else { return };

        // The dialog's settings and edited rows into the draft.
        let d = &mut self.print_draft;
        let before = d.printer.clone();
        d.copies = settings.copies;
        d.collate = settings.collate;
        d.grayscale = settings.grayscale;
        d.duplex = duplex_from_ui(settings.duplex);
        d.printer = match &settings.destination {
            Destination::Printer(name) if !name.is_empty() => Some(name.clone()),
            _ => None,
        };
        if chosen.is_some() {
            d.printer_picked = true;
        }
        body::draft_from_fields(d, &fields, &edited);
        // A change the dialog's own rows could not file on their own (a page marked, a range read)
        // sends the dialog drawing again, so the rows it feeds show this pass.
        if self.print_repaint {
            self.print_repaint = false;
            ctx.request_repaint();
        }
        let printer_changed = chosen.is_some() && d.printer != before;
        if printer_changed {
            d.show_driver_options = false;
            d.driver_error = None;
            // What this printer was last printed with (#2001).
            d.apply_setup();
            d.reset_unoverridden_custom_paper();
            d.apply_printer_papers(Vec::new());
        }
        #[cfg(not(target_arch = "wasm32"))]
        if printer_changed && let Some(p) = self.print_draft.printer.clone() {
            self.read_papers_in_background(p);
        }

        if let Some(action) = action {
            self.print_action(&action, &sizes);
        }
        if settings_clicked {
            self.toggle_driver_options();
        }
        let d = &mut self.print_draft;
        match step {
            Some(PagerStep::Back) => d.sheet = d.sheet.saturating_sub(1),
            Some(PagerStep::Next) => d.sheet = d.sheet.saturating_add(1),
            None => {}
        }
        if d.handling == Handling::Label {
            self.read_label_crops(id);
        }

        // The layout, once per pass; the sheet index is clamped here.
        let d = &mut self.print_draft;
        let settings_result = d.settings(sizes.len(), &labels);
        let laid = settings_result.as_ref().ok().map(|s| print::layout(&sizes, s));
        // Creep within its field's range can still be too much for a thick booklet.
        let too_much_creep = d.handling == Handling::Booklet && d.creep > 0.0 && matches!(laid, Some(Err(_)));
        let sheets = laid.and_then(Result::ok).unwrap_or_default();
        d.sheet = d.sheet.min(sheets.len().saturating_sub(1));
        // The page the preview stands on, for the Black and white row beside it.
        d.previewed_page = sheets.get(d.sheet).and_then(|s| s.placed.first()).map_or(0, |p| p.page);

        let thumbs = Thumbnails::<PrintPage>::in_context(ctx, "print-preview", ThumbnailOptions::new().max_side(PREVIEW_MAX_SIDE as u32));
        // PLAN: assumed DocPages::new(&Session, DocId) -> DocPages (pdf-canvas-w10)
        let pages = DocPages::new(&self.session, id);
        let input = SheetInput {
            d: &self.print_draft,
            sizes: &sizes,
            labels: &labels,
            settings: &settings_result,
            sheets: &sheets,
            too_much_creep,
            paper_px,
        };
        let (sheet, pager) = sheet::build(input, &thumbs, &pages, ctx);
        // Print waits while the page range or another setting names no job.
        let settings_valid = settings_result.is_ok();
        let d = &self.print_draft;
        let new_fields = body::fields_from_draft(d);
        let sections = body::build(d, &sizes, self.units, d.area.is_some(), no_printers);
        let (duplex, booklet) = (duplex_to_ui(d.duplex), d.handling == Handling::Booklet);

        let Some(dialog) = self.dialogs.get_mut::<HostedPrint>() else { return };
        let rows = dialog.fields_mut();
        for (key, value) in new_fields.iter() {
            if rows.get(key) != Some(value) {
                rows.set(key, value.clone());
            }
        }
        // `apply_setup` can change two-sided; the dialog's other settings were just read from it.
        dialog.state_mut().settings.duplex = duplex;
        dialog.set_sections(sections);
        dialog.set_sheet(sheet);
        dialog.set_preview_pager(pager);
        dialog.set_duplex_by_layout(booklet);
        dialog.set_settings_valid(settings_valid);

        if ok.is_some() {
            match self.print_now(ctx) {
                Ok(PrintStart::Sent) => self.answer_print(Ok(())),
                // The Save as PDF continuation answers the held OK.
                Ok(PrintStart::Picking) => {}
                Err(reason) => self.answer_print(Err(Label::from(reason))),
            }
        }
    }

    /// Shows the printer the app chose outside the dialog (a fresh list's default, the one printed to last) and the
    /// two-sided choice its setup brought back in the open dialog, whose settings the next pass reads into the draft:
    /// the dialog's own fallback for a printer the list doesn't have would otherwise win.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn show_chosen_printer(&mut self) {
        let Some(printer) = self.print_draft.printer.clone() else { return };
        let duplex = duplex_to_ui(self.print_draft.duplex);
        let Some(dialog) = self.dialogs.get_mut::<HostedPrint>() else { return };
        let settings = &mut dialog.state_mut().settings;
        settings.destination = Destination::Printer(printer);
        settings.duplex = duplex;
    }

    fn answer_print(&mut self, answer: Result<(), Label>) {
        if let Some(dialog) = self.dialogs.get_mut::<HostedPrint>() {
            dialog.answer_ok(answer);
        }
    }

    /// One action a row or a title-row button of the dialog filed.
    fn print_action(&mut self, action: &str, sizes: &[(f64, f64)]) {
        let units = self.units;
        if action == "paper.setup" {
            self.page_setup();
            return;
        }

        // Use, Export… and Import… need the whole app (the notice, the file pickers), so they run
        // before the draft is borrowed.
        match action {
            "print.more_settings" => return self.open_print_settings(),
            "preset.use" => return self.use_preset(),
            "preset.export" => return self.export_preset(),
            "preset.import" => return self.import_preset(),
            _ => {}
        }
        // A row's own Remove: the action names the row, so the one the reader pointed at goes, not
        // merely the last one. Read before the draft is borrowed, like the page row's action.
        if let Some(at) = action.strip_prefix("rule.remove.").and_then(|n| n.parse::<usize>().ok()) {
            if at < self.print_draft.rules.len() {
                self.print_draft.rules.remove(at);
                self.print_repaint = true;
            }
            return;
        }

        // A page pressed in the Black and white row prints grey, or gives its colour back.
        if let Some(page) = action.strip_prefix("page.gray:").and_then(|p| p.parse::<usize>().ok()) {
            if page < sizes.len() {
                self.print_draft.toggle_gray_page(page);
                self.print_repaint = true;
            }
            return;
        }
        let d = &mut self.print_draft;
        match action {
            "custom" => {
                d.custom_new = match d.custom_new {
                    Some(_) => None,
                    None => Some((String::new(), String::new(), String::new())),
                };
            }
            "custom.add" => {
                if let Some(paper) = body::typed_custom_paper(d, units) {
                    d.add_custom_paper(paper);
                    d.custom_new = None;
                }
            }
            "custom.cancel" => d.custom_new = None,
            "paper.remove" => {
                d.remove_custom_paper();
                d.paper_overridden = true;
            }
            "paper.match" => {
                if let Some(paper) = sizes.get(d.current_page).and_then(|&source| d.matching_paper(source)) {
                    d.paper = paper;
                    d.paper_overridden = true;
                    // A paper picked outright: nothing for leaving Label to give back.
                    d.paper_before_label = None;
                    d.handling = Handling::Size;
                    d.size = print::SizeMode::Actual;
                    d.orientation = print::Orientation::Auto;
                    d.sheet = 0;
                }
            }
            // The job's own rules: a range that prints apart from the rest, this job's only.
            "rules.add" => d.rules.push(super::draft::RuleDraft {
                pages: String::new(),
                paper: "base".into(),
                orientation: "base".into(),
                size: "base".into(),
                scale: 100.0,
                color: "base".into(),
                content: "base".into(),
            }),
            "rules.remove" => {
                d.rules.pop();
            }
            // The typed pages of the Black and white row, read as Pages reads a range.
            "rules.gray_typed" => {
                let Some(typed) = d.gray_typed.clone() else { return };
                let count = sizes.len();
                let labels: Vec<String> = (1..=count).map(|i| i.to_string()).collect();
                match print::select_pages(count, Some(typed.as_str()), &labels, d.subset, false) {
                    Ok(pages) => {
                        d.gray_pages.extend(pages);
                        d.gray_pages.sort_unstable();
                        d.gray_pages.dedup();
                        d.gray_error = None;
                        // The marked pages are the row now, each a button of its own.
                        d.gray_typed = None;
                    }
                    Err(e) => d.gray_error = Some(e.said(&crate::i18n::words).to_string()),
                }
            }
            "driver.done" => d.show_driver_options = false,
            "driver.reset" => d.driver_choices.clear(),
            // Templates (#8554 (e)): the preset being edited starts as the chosen one (or as this
            // dialog's choices), and Save/Remove/Use/Export/Import act on it.
            // New starts from the preset picked (its name and rules, to change and save back), or
            // from nothing when the row says "this job's settings".
            "preset.new" => {
                // Cloned out first: the draft is written while the preset list is read.
                let drafted = d.preset_pick.as_deref().and_then(|n| d.preset(n)).map(|p| super::draft::PresetDraft {
                    original: Some(p.name.clone()),
                    name: p.name.clone(),
                    rules: p.rules.iter().map(super::draft::RuleDraft::from_rule).collect(),
                });
                d.preset_draft = Some(drafted.unwrap_or_default());
            }
            "preset.rule.add" => {
                let pd = d.preset_draft.get_or_insert_with(Default::default);
                pd.rules.push(super::draft::RuleDraft {
                    pages: String::new(),
                    paper: "base".into(),
                    orientation: "base".into(),
                    size: "base".into(),
                    scale: 100.0,
                    color: "base".into(),
                    content: "base".into(),
                });
            }
            "preset.rule.remove" => {
                if let Some(pd) = d.preset_draft.as_mut() {
                    pd.rules.pop();
                }
            }
            "preset.save" => {
                if let Some(pd) = d.preset_draft.take() {
                    let rules: Vec<print::PresetRule> = pd.rules.iter().filter_map(super::draft::RuleDraft::to_rule).collect();
                    // Saving under a name replaces the preset of that name; a new name typed over
                    // the preset being changed renames it, so the old entry goes once the new one
                    // is kept.
                    let kept = d.save_preset(&pd.name, rules);
                    if let (Some(old), Some(name)) = (pd.original.as_deref(), kept.as_deref())
                        && old != name
                    {
                        d.remove_preset(old);
                    }
                    // Saving a preset picks it: what prints next is what was just saved.
                    if let Some(preset) = kept.and_then(|name| d.preset(&name).cloned()) {
                        d.apply_preset(&preset);
                    }
                }
            }
            "preset.cancel" => d.preset_draft = None,
            "preset.remove" => {
                if let Some(name) = d.preset_pick.clone() {
                    d.remove_preset(&name);
                    d.preset_pick = None;
                    if d.preset_draft.as_ref().and_then(|p| p.original.as_deref()) == Some(name.as_str()) {
                        d.preset_draft = None;
                    }
                }
            }
            _ => {}
        }
    }

    /// Use the preset chosen in the Templates row (#8554 (e)): its base groups become the
    /// dialog's. Its rules take their pages out of whatever the Pages row prints and print them
    /// apart; the Pages row itself stays the job's.
    fn use_preset(&mut self) {
        let Some(name) = self.print_draft.preset_pick.clone() else { return };
        let Some(preset) = self.print_draft.preset(&name).cloned() else { return };
        self.print_draft.apply_preset(&preset);
        self.notify_fmt("Preset \"{name}\" applied", &[("name", &name)]);
    }

    /// Write the preset chosen in the Templates row to a file (`.pdfcraft-print.json`), so it can
    /// be used on another computer. The desktop asks where; the browser downloads it, its file
    /// service turning a save under a plain name into one.
    fn export_preset(&mut self) {
        let Some(name) = self.print_draft.preset_pick.clone() else { return };
        let Some(preset) = self.print_draft.preset(&name).cloned() else { return };
        let bytes = match serde_json::to_vec_pretty(&print::preset::to_json(&[preset])) {
            Ok(bytes) => bytes,
            Err(e) => return self.notify_error(e),
        };
        #[cfg(not(target_arch = "wasm32"))]
        {
            let request = craft::host::PickRequest::save("print-preset")
                .title(tl!("Export a print preset").to_string())
                .file_name(format!("{name}.pdfcraft-print.json"))
                .filter("Print preset", &["json"]);
            self.pick_first(request, None, move |app, _, mut path| {
                if path.extension().is_none() {
                    path.set_extension("json");
                }
                match craft::atomic::atomic_write(&path, &bytes) {
                    Ok(()) => app.notify_fmt("Preset written to {path}", &[("path", &path.display().to_string())]),
                    Err(e) => app.notify_fmt("Couldn't write {path}: {e}", &[("path", &path.display().to_string()), ("e", &e.to_string())]),
                }
            });
        }
        #[cfg(target_arch = "wasm32")]
        let file = format!("{name}.pdfcraft-print.json");
        #[cfg(target_arch = "wasm32")]
        match self.host.files().write(std::path::Path::new(&file), &bytes, WriteIntent::SaveAs) {
            Ok(_) => self.notify_fmt("Preset \"{name}\" downloaded", &[("name", &file)]),
            Err(e) => self.notify_fmt("Couldn't download {name}: {e}", &[("name", &file), ("e", &e.to_string())]),
        }
    }

    /// Read a preset file into the list, under the name it carries (or a numbered one when that
    /// name is taken), so importing the same file twice never loses a preset.
    fn import_preset(&mut self) {
        let request = craft::host::PickRequest::open("print-preset")
            .title(tl!("Import a print preset").to_string())
            .filter("Print preset", &["json"]);
        self.pick_file(request, None, move |app, _, picked| {
            // The file is read through the host's service as every pick is: from where it lies on
            // the desktop, or what the browser handed over.
            let (name, bytes) = match app.read_picked(picked).map(|files| files.into_iter().next()) {
                Ok(Some(file)) => file,
                Ok(None) => return,
                Err((name, e)) => return app.notify_fmt("Couldn't read {name}: {e}", &[("name", &name), ("e", &e)]),
            };
            let read = serde_json::from_slice::<serde_json::Value>(&bytes).map_err(|e| e.to_string());
            let read = read.and_then(|v| print::preset::from_json(&v).ok_or_else(|| "the file holds no print preset".to_string()));
            match read {
                Ok(mut presets) => {
                    let Some(mut preset) = presets.pop() else { return };
                    // A name already on the list takes a number, so importing a file twice never
                    // loses a preset.
                    let bare = preset.name.clone();
                    let mut n = 2;
                    while app.print_draft.presets.iter().any(|p| p.name == preset.name) {
                        preset.name = format!("{bare} ({n})");
                        n += 1;
                    }
                    let name = preset.name.clone();
                    app.print_draft.presets.insert(0, preset);
                    app.print_draft.presets.truncate(print::MAX_PRESETS);
                    app.print_draft.preset_pick = Some(name.clone());
                    app.notify_fmt("Preset \"{name}\" imported", &[("name", &name)]);
                }
                Err(e) => app.notify_fmt("Couldn't read {name}: {e}", &[("name", &name), ("e", &e)]),
            }
        });
    }

    /// Page Setup…: the driver's paper and orientation dialog, owned by the main window.
    fn page_setup(&mut self) {
        // The print dialog is the active window, so the driver's dialog stays in front of it.
        #[cfg(windows)]
        let parent = winsafe::HWND::GetActiveWindow().map(|h| h.ptr() as isize);
        #[cfg(not(windows))]
        let parent = None;
        let d = &mut self.print_draft;
        let Some(p) = d.printer.clone() else { return };
        d.driver_error = None;
        match spool::show_printer_properties(&p, parent) {
            Ok(Some((name, size))) => d.apply_driver_paper(name, size),
            Ok(None) => {}
            Err(e) => d.driver_error = Some(e.to_string()),
        }
    }

    /// Properties…: the driver's preferences on Windows, otherwise the driver's options for this print, read off the
    /// GUI thread (#1818).
    fn toggle_driver_options(&mut self) {
        let d = &mut self.print_draft;
        let Some(p) = d.printer.clone() else { return };
        if spool::HAS_PRINTER_PREFERENCES {
            d.driver_error = spool::open_printer_preferences(&p).err().map(|e| e.to_string());
            return;
        }
        let read = d.driver_options.as_ref().is_none_or(|(read_for, _)| *read_for != p) && d.driver_options_loading.as_deref() != Some(p.as_str());
        if read {
            d.driver_options = None;
            d.driver_choices.clear();
            d.driver_options_loading = Some(p.clone());
        }
        d.show_driver_options = !d.show_driver_options;
        #[cfg(not(target_arch = "wasm32"))]
        if read {
            self.read_options_in_background(p);
        }
    }
}

/// A page's width and height in points.
type PageSize = (f64, f64);

/// The room More Settings opens with, and the least it may be stretched to: the grid's cards need the width for a
/// few columns, and the height for the pages to show under the window's note.
const PRINT_SETTINGS_ROOM: egui::Vec2 = egui::vec2(720.0, 860.0);
const PRINT_SETTINGS_LEAST: egui::Vec2 = egui::vec2(520.0, 520.0);

/// The More Settings grid's zoom when nothing else was set: one, the page as big as the grid's card.
pub(crate) const DEFAULT_PRINT_GRID_ZOOM: f32 = 1.0;

/// What the Print dialog's More Settings window holds between passes: the pages picked there, and the page its grid
/// shows as current.
pub(crate) struct PrintSettings {
    /// The pages the window's grid has picked (0-based); OK makes them the pages the job prints.
    picked: craft::behavior::Selection<usize>,
    /// The document whose pages the grid shows.
    doc: pdfcraft_engine::DocId,
    /// The page the grid calls current.
    current: usize,
}

impl PrintSettings {
    fn new(doc: pdfcraft_engine::DocId, current: usize, picked: Vec<usize>) -> Self {
        PrintSettings { picked: craft::behavior::Selection::new(picked, None, None), doc, current }
    }

    /// The pages picked in the grid, each once and in page order: the pages the job prints once OK is pressed.
    fn picked_out(&self) -> Vec<usize> {
        let mut pages = self.picked.items.clone();
        pages.sort_unstable();
        pages.dedup();
        pages
    }
}

impl PdfCraftApp {
    /// Opens the Print window's More Settings: the document's pages on a grid, as Organize shows them, where the pages
    /// this job prints are picked. The window opens on the job as it stands.
    pub(super) fn open_print_settings(&mut self) {
        let Some((index, id)) = self.active_ids() else { return };
        let Some((_, labels)) = self.page_geometry(id) else { return };
        let count = labels.len();
        let current = self.views.get(index).map_or(0, |v| v.current()).min(count.saturating_sub(1));
        // The window opens on the pages the job prints now; a range that does not read as pages leaves it on the
        // whole document, which the grid's picks then narrow.
        let d = &self.print_draft;
        let picked = match d.which {
            Which::All => (0..count).collect(),
            Which::Current => vec![current],
            Which::Selected => d.selected.clone(),
            Which::Area => d.area.map(|(page, _)| page).into_iter().collect(),
            Which::Range => {
                print::select_pages(count, Some(d.range.as_str()), &labels, print::Subset::All, false).unwrap_or_else(|_| (0..count).collect())
            }
        };
        self.print_settings = Some(PrintSettings::new(id, current, picked));
    }

    /// Shows the More Settings window for this pass and takes its answer: OK makes the picked pages the pages the job
    /// prints and closes the window; Cancel and the close action drop it, leaving the job as it was.
    pub(crate) fn show_print_settings(&mut self, ui: &mut egui::Ui) {
        let Some(mut settings) = self.print_settings.take() else { return };
        // The window belongs to the Print window, over which it shows: with that one gone, so is this.
        if self.dialogs.get::<HostedPrint>().is_none() {
            return;
        }
        let Some(count) = self.session.get(settings.doc).map(|d| d.info.pages.len()) else { return };
        settings.current = settings.current.min(count.saturating_sub(1));
        // The grid lists the document's pages as the app's own view of it has them, its edits included.
        let Some(view) = self.views.iter().find(|v| v.id == settings.doc) else { return };
        let pages = DocPages::new(&self.session, settings.doc).revisions(&view.revisions);
        let mut zoom = f64::from(self.print_grid_zoom);
        let answer = print_settings_window(ui, &pages, &mut settings, &mut zoom);
        // The grid's zoom is the session's, so the next opening shows the pages as this one was left.
        self.print_grid_zoom = zoom as f32;
        match answer {
            // Still open: the window keeps what it shows for the next pass.
            None => self.print_settings = Some(settings),
            // OK (or Enter): the window's picks are the job's pages, and the Print window shows them.
            Some(DialogResult::Ok(())) => {
                self.print_draft.selected = settings.picked_out();
                self.print_draft.which = Which::Selected;
                self.print_repaint = true;
            }
            // Cancel, Escape and the title's close: the job keeps the pages it had. `DialogResult` is
            // non-exhaustive, so any other answer is read the same way: the window went without a pick.
            Some(_) => {}
        }
    }
}

/// Draws the More Settings window over `pages`, keeping what it shows in `settings` and `zoom`: `None` while it stays
/// open, and its answer once it closed.
fn print_settings_window(ui: &mut egui::Ui, pages: &DocPages<'_>, settings: &mut PrintSettings, zoom: &mut f64) -> Option<DialogResult<()>> {
    // A job prints pages: OK waits until the grid has at least one of them picked out. The picks are read after the
    // body ran, so a click enables OK in the pass it is made.
    let some_picked = Cell::new(!settings.picked.items.is_empty());
    let mut open = true;
    let shown = Dialog::new(tl!("More Settings"))
        .opened(Bind::bound(&mut open))
        // Room for the grid, as Organize has it: the pages wrap into a few columns, and the reader stretches it.
        .resizable(true)
        .overlay(|overlay| overlay.size(PRINT_SETTINGS_ROOM).min_size(PRINT_SETTINGS_LEAST))
        .buttons([
            FooterButton::new(tl!("OK"), DialogRole::Accept).enabled(some_picked.get()),
            FooterButton::new(tl!("Cancel"), DialogRole::Cancel),
        ])
        .settle_buttons(|_, buttons| {
            for ok in buttons.iter_mut().filter(|button| button.role() == DialogRole::Accept) {
                ok.set_enabled(some_picked.get());
            }
        })
        .show(ui, |ui, _| {
            Text::new(tl!("Pick the pages this job prints. Paper, two-sided and the rest are set in the Print window.")).show(ui);
            let grid = PageThumbnails::new(tl!("Pages"), pages, &mut settings.picked, settings.current, DataColor::new(egui::Color32::WHITE))
                .id(egui::Id::unique("print-settings-pages"))
                // The grid shows this document as it is; it changes nothing in it.
                .editable(false)
                .size(zoom);
            for event in grid.show(ui).events {
                if let ThumbnailEvent::Go(page) = event {
                    settings.current = page;
                }
            }
            some_picked.set(!settings.picked.items.is_empty());
        });
    shown.output.result(|| ())
}
