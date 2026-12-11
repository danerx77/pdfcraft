use super::setups::{self, PrinterSetup};
use super::{Binding, BookletSubset, Content, Layout, Orientation, PageOrder, SizeMode, Subset, print, spool};
use pdfcraft_engine::print::PAPERS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    All,
    Current,
    Range,
    /// The pages picked in the Pages panel or the organize grid when the dialog opened.
    Selected,
    /// Only the area chosen with Snapshot (`PrintDraft::area`).
    Area,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handling {
    Size,
    Poster,
    Multiple,
    Booklet,
    /// Shipping label: cut to the printed area, turned upright, one per sheet.
    Label,
}

/// The percent a custom scale can be (the dialog's field and a saved setting).
pub const CUSTOM_SCALE: std::ops::RangeInclusive<f64> = 1.0..=1000.0;

/// The resolutions the Print dialog offers for Print as image, in dots per inch.
pub const IMAGE_DPI: [f64; 3] = [150.0, 300.0, 600.0];

#[derive(Clone, Debug, PartialEq)]
pub struct PrintDraft {
    /// The unit the sheet size is shown in (Preferences).
    pub units: crate::units::Unit,
    /// The user chose the printer, so a list arriving late doesn't move it to the default.
    pub printer_picked: bool,
    /// `None` = Save as PDF.
    pub printer: Option<String>,
    pub copies: u32,
    pub collate: bool,
    pub grayscale: bool,
    /// `None` = the printer's own default (its Properties), as Acrobat does.
    pub duplex: Option<spool::Duplex>,
    pub which: Which,
    pub range: String,
    /// The pages `Which::Selected` prints (0-based, in page order); empty when none were picked.
    pub selected: Vec<usize>,
    /// The area Snapshot's Print area… asked for: (page, rectangle in display space, points, y up).
    pub area: Option<(usize, [f64; 4])>,
    pub subset: Subset,
    pub reverse: bool,
    pub handling: Handling,
    pub size: SizeMode,
    pub custom_scale: f64,
    pub per_sheet: usize,
    /// Pages per sheet: Custom, `cols` across by `rows` down instead of `per_sheet`.
    pub custom_grid: bool,
    pub cols: usize,
    pub rows: usize,
    pub order: PageOrder,
    pub border: bool,
    pub auto_rotate: bool,
    pub booklet_subset: BookletSubset,
    pub binding: Binding,
    /// Booklet creep compensation, points per sheet.
    pub creep: f64,
    pub poster_scale: f64,
    pub overlap: f64,
    pub cut_marks: bool,
    pub orientation: Orientation,
    pub content: Content,
    /// Print as image (Acrobat's Advanced Print Setup) at `dpi`.
    pub as_image: bool,
    pub dpi: f64,
    /// Index into the paper list: the standard sizes, then `custom_papers`.
    pub paper: usize,
    /// Paper sizes added with Custom…, kept with the settings.
    pub custom_papers: Vec<crate::print_paper::CustomPaper>,
    /// The custom paper being added: name, width and height as typed (the preferences' unit).
    pub custom_new: Option<(String, String, String)>,
    /// The paper chosen before Label put label stock in, so leaving Label gives it back (#3564).
    pub paper_before_label: Option<usize>,
    /// Whether the user has explicitly chosen or overridden the paper size.
    pub paper_overridden: bool,
    /// The list of papers available for selection (standard PAPERS plus any detected from the driver).
    pub papers: Vec<(String, (f64, f64))>,
    /// The sheet shown in the preview (0-based).
    pub sheet: usize,
    pub current_page: usize,
    /// The printer driver's own options and the printer they were read for (Properties…, CUPS).
    pub driver_options: Option<(String, Vec<spool::PrinterOption>)>,
    /// Driver options set away from the printer's defaults, for `driver_options`' printer.
    pub driver_choices: std::collections::BTreeMap<String, String>,
    pub show_driver_options: bool,
    /// Why the printer's preferences window didn't open (Windows).
    pub driver_error: Option<String>,
    /// Label: turn a further 180°.
    pub label_flip: bool,
    /// Label: each page's printed area and text direction, read when Label is chosen
    /// ([`PdfCraftApp::read_label_crops`]); empty until then.
    pub crops: Vec<Option<print::Crop>>,
    /// The pages `crops` were read for, so a changed page selection reads them again.
    pub crop_pages: Option<Vec<usize>>,
    /// The printer whose options are being read in the background (CUPS runs `lpoptions`,
    /// which a stuck CUPS can hold up; #1818). The panel says so meanwhile.
    pub driver_options_loading: Option<String>,
    /// The printer whose papers and default paper are being read in the background.
    pub papers_loading: Option<String>,
    /// Whether each printer's driver takes two-sided settings, as read in the background for
    /// the printer picked (see [`TwoSidedSource`](super::TwoSidedSource)); `None` when it couldn't be read.
    pub two_sided: std::collections::BTreeMap<String, Option<bool>>,
    /// The paper, sizing and two-sided choice each printer was last printed with, the printer
    /// printed to last first; kept across restarts (#2001).
    pub setups: Vec<(String, PrinterSetup)>,
    /// The saved print presets, in the order they are listed (#8554 (e)): a base of this
    /// dialog's choices and rules that print some pages apart. Kept with the settings, so the
    /// next run of the same batch prints the same way.
    pub presets: Vec<print::Preset>,
    /// The preset being edited in the Templates rows (`None` while none is), its name as typed
    /// and the rule rows: page range, paper, orientation, sizing and black and white.
    pub preset_draft: Option<PresetDraft>,
    /// The preset the Templates row has picked (`None`: this job's own settings).
    pub preset_pick: Option<String>,
    /// Acrobat's "Choose paper source by PDF page size": each page prints on the paper its own
    /// size names, so a document of mixed sizes prints without picking a sheet by hand.
    pub paper_by_page: bool,
    /// The pages that print differently from the dialog's base — black and white, another paper,
    /// another size — this job's own, beside a saved preset's rules. `pages` is typed as Pages is.
    pub rules: Vec<RuleDraft>,
    /// The pages marked black and white by clicking them in the preview (0-based). They print in a
    /// job of their own, in grey, as Acrobat's page-by-page grey does; the job's colour is
    /// untouched for the rest.
    pub gray_pages: Vec<usize>,
    /// The pages typed into the Black and white row, before they are read (`Err` when they can't be).
    pub gray_typed: Option<String>,
    /// Why the typed pages couldn't be read, said under the row.
    pub gray_error: Option<String>,
    /// The first page the preview's sheet shows, so the Black and white row can mark it: a press on
    /// the sheet is the drag of its image box in `craft`, which has no click of its own.
    pub previewed_page: usize,
}

impl Default for PrintDraft {
    fn default() -> Self {
        PrintDraft {
            units: Default::default(),
            printer_picked: false,
            printer: None,
            copies: 1,
            collate: true,
            grayscale: false,
            duplex: None,
            which: Which::All,
            range: String::new(),
            selected: Vec::new(),
            area: None,
            subset: Subset::All,
            reverse: false,
            handling: Handling::Size,
            size: SizeMode::Fit,
            custom_scale: 100.0,
            per_sheet: 2,
            custom_grid: false,
            cols: 2,
            rows: 1,
            order: PageOrder::Horizontal,
            border: false,
            auto_rotate: true,
            booklet_subset: BookletSubset::BothSides,
            binding: Binding::Left,
            creep: 0.0,
            poster_scale: 200.0,
            overlap: 18.0,
            cut_marks: true,
            orientation: Orientation::Auto,
            content: Content::DocumentAndMarkups,
            as_image: false,
            dpi: 300.0,
            paper: 0,
            custom_papers: Vec::new(),
            custom_new: None,
            paper_before_label: None,
            paper_overridden: false,
            papers: default_papers(),
            sheet: 0,
            current_page: 0,
            driver_options: None,
            driver_choices: Default::default(),
            show_driver_options: false,
            driver_error: None,
            label_flip: false,
            crops: Vec::new(),
            crop_pages: None,
            driver_options_loading: None,
            papers_loading: None,
            two_sided: Default::default(),
            setups: Vec::new(),
            presets: Vec::new(),
            preset_draft: None,
            preset_pick: None,
            paper_by_page: false,
            rules: Vec::new(),
            gray_pages: Vec::new(),
            gray_typed: None,
            gray_error: None,
            previewed_page: 0,
        }
    }
}

/// What the Templates rows edit: the preset's name, the base it starts from, and its rules.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PresetDraft {
    /// The preset being changed, when it exists already; a new one has no name yet.
    pub original: Option<String>,
    pub name: String,
    pub rules: Vec<RuleDraft>,
}

/// One rule being edited: the page range as typed and the settings that set it apart, each
/// `None` while it leaves the preset's base.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RuleDraft {
    pub pages: String,
    /// `"base"`, or a paper's name.
    pub paper: String,
    /// `"base"`, `auto`, `portrait` or `landscape`.
    pub orientation: String,
    /// `"base"`, or `fit`, `actual`, `shrink`, `custom`.
    pub size: String,
    /// The percent a `custom` sizing prints at.
    pub scale: f64,
    /// `"base"`, `color` or `gray`.
    pub color: String,
    /// `"base"`, `image` or `vector`: this range prints as a picture, or as text, whatever the
    /// job's own Print as image says. A page whose text a printer garbles (a CAD sheet's tables)
    /// needs the picture while the rest of the document does not.
    pub content: String,
}

impl RuleDraft {
    /// The rule as a preset keeps it; an empty range with nothing set is `None` (nothing to save).
    pub fn to_rule(&self) -> Option<print::PresetRule> {
        let pick = |v: &str| (v != "base" && !v.is_empty()).then(|| v.to_owned());
        let rule = print::PresetRule {
            pages: (!self.pages.trim().is_empty()).then(|| print::PageRange { text: self.pages.trim().to_owned() }),
            paper: pick(&self.paper),
            orientation: match self.orientation.as_str() {
                "auto" => Some(print::Orientation::Auto),
                "portrait" => Some(print::Orientation::Portrait),
                "landscape" => Some(print::Orientation::Landscape),
                _ => None,
            },
            size: match self.size.as_str() {
                "fit" => Some(print::SaveSize::Fit),
                "actual" => Some(print::SaveSize::Actual),
                "shrink" => Some(print::SaveSize::Shrink),
                "custom" => Some(print::SaveSize::Custom(self.scale)),
                _ => None,
            },
            grayscale: match self.color.as_str() {
                "gray" => Some(true),
                "color" => Some(false),
                _ => None,
            },
            as_image: match self.content.as_str() {
                "image" => Some(true),
                "vector" => Some(false),
                _ => None,
            },
        };
        (!rule.is_empty()).then_some(rule)
    }

    /// [`RuleDraft::to_rule`] read back, for editing a saved rule.
    pub fn from_rule(rule: &print::PresetRule) -> Self {
        RuleDraft {
            pages: rule.pages.as_ref().map(|p| p.text.clone()).unwrap_or_default(),
            paper: rule.paper.clone().unwrap_or_else(|| "base".into()),
            orientation: rule.orientation.map_or_else(|| "base".into(), print::names::orientation).to_owned(),
            size: rule.size.map_or_else(|| "base".into(), |s| print::names::size_mode(s.to_mode())).to_owned(),
            scale: match rule.size {
                Some(print::SaveSize::Custom(p)) => p,
                _ => 100.0,
            },
            color: match rule.grayscale {
                Some(true) => "gray".into(),
                Some(false) => "color".into(),
                None => "base".into(),
            },
            content: match rule.as_image {
                Some(true) => "image".into(),
                Some(false) => "vector".into(),
                None => "base".into(),
            },
        }
    }
}

/// Standard fallback paper presets.
pub fn default_papers() -> Vec<(String, (f64, f64))> {
    PAPERS.iter().map(|(n, s)| (n.to_string(), *s)).collect()
}

impl PrintDraft {
    /// This job's own rules — the pages that print black and white, on another paper, at another
    /// size or scale — as a preset, so they split the print exactly as a saved preset's rules do.
    /// A rule that asks for nothing is left out; `None` when none is left.
    pub fn own_rules(&self) -> Option<print::Preset> {
        let rules = self.own_rule_list();
        (!rules.is_empty()).then(|| print::Preset { rules, ..print::Preset::default() })
    }

    /// Whether `page` (0-based) prints black and white: the job's colour, or the page marked grey.
    /// A page marked back to colour while the job prints grey prints colour, in a job of its own.
    pub fn gray_page(&self, page: usize) -> bool {
        match self.gray_pages.binary_search(&page) {
            Ok(_) => true,
            Err(_) => self.grayscale,
        }
    }

    /// Marks `page` (0-based) black and white, or gives back the job's colour when it is marked.
    pub fn toggle_gray_page(&mut self, page: usize) {
        match self.gray_pages.binary_search(&page) {
            Ok(at) => {
                self.gray_pages.remove(at);
            }
            Err(at) => self.gray_pages.insert(at, page),
        }
    }

    /// The marked pages as rules, one per run of pages, so the print splits into a grey job and
    /// the rest as a preset's rules would split it.
    pub fn gray_rules(&self) -> Vec<print::PresetRule> {
        let mut rules: Vec<print::PresetRule> = Vec::new();
        let mut run: Vec<usize> = Vec::new();
        for &page in &self.gray_pages {
            let joins = run.last().is_some_and(|last| *last + 1 == page);
            if !joins
                && let Some(rule) = gray_rule(&run)
            {
                rules.push(rule);
                run.clear();
            }
            run.push(page);
        }
        if let Some(rule) = gray_rule(&run) {
            rules.push(rule);
        }
        rules
    }

    /// The pages marked black and white, then this job's own rules: what printing splits the job
    /// by, the grey pages first so a range a rule names keeps its own colour.
    pub fn own_rule_list(&self) -> Vec<print::PresetRule> {
        let mut rules = self.gray_rules();
        // A row with no pages names every page, which the row never means: a page is set apart
        // by naming it, so an empty row waits until it has one.
        rules.extend(self.rules.iter().filter(|r| !r.pages.trim().is_empty()).filter_map(RuleDraft::to_rule));
        rules
    }

    /// The rules Acrobat's "Choose paper source by PDF page size" prints by: the pages of each
    /// size the document has, in one rule that names the paper of that size and prints it at
    /// Actual size, so a mixed-size document reaches the right tray page by page.
    ///
    /// The size the dialog's own Paper names is left out: its pages already print there.
    pub fn paper_by_page_rules(&self, sizes: &[(f64, f64)]) -> Vec<print::PresetRule> {
        if !self.paper_by_page {
            return Vec::new();
        }
        // The sizes in the order they first appear, each with its pages, as Pages reads a range.
        let mut groups: Vec<((f64, f64), Vec<usize>)> = Vec::new();
        for (page, &size) in sizes.iter().enumerate() {
            match groups.iter_mut().find(|(s, _)| (s.0 - size.0).abs() <= 0.5 && (s.1 - size.1).abs() <= 0.5) {
                Some((_, pages)) => pages.push(page),
                None => groups.push((size, vec![page])),
            }
        }
        let base = self.paper_size();
        let mut rules = Vec::new();
        for (size, pages) in groups {
            if (size.0 - base.0).abs() <= 0.5 && (size.1 - base.1).abs() <= 0.5 {
                continue;
            }
            let Some(index) = self.matching_paper(size) else { continue };
            // Only a paper of the page's own size: the first listed size would print the page on
            // the wrong sheet, which is what the switch exists to avoid.
            let picked = self.paper_size_at(index);
            let square = |s: (f64, f64)| (s.0.min(s.1), s.0.max(s.1));
            let (a, b) = (square(picked), square(size));
            if (a.0 - b.0).abs() > 0.5 || (a.1 - b.1).abs() > 0.5 {
                continue;
            }
            let name = self.paper_name_at(index);
            let text = pages_runs(&pages);
            rules.push(print::PresetRule {
                pages: Some(print::PageRange { text }),
                paper: Some(name),
                size: Some(print::SaveSize::Actual),
                ..print::PresetRule::default()
            });
        }
        rules
    }

    /// Find the index of a paper in `self.papers` matching `size`, allowing for orientation.
    pub fn matching_paper(&self, size: (f64, f64)) -> Option<usize> {
        print::matching_paper(size).or_else(|| {
            self.papers.iter().position(|(_, p)| {
                ((p.0 - size.0).abs() <= 0.5 && (p.1 - size.1).abs() <= 0.5) || ((p.0 - size.1).abs() <= 0.5 && (p.1 - size.0).abs() <= 0.5)
            })
        })
    }

    /// Whether automatic paper detection for the selected printer is in progress and unresolved.
    ///
    /// When true, the user has not explicitly chosen or overridden the paper, and the selected
    /// printer's media sizes and default paper are still being read in the background off the GUI thread.
    pub fn papers_loading(&self) -> bool {
        let Some(p) = self.printer.as_deref() else { return false };
        !self.paper_overridden && self.papers_loading.as_deref() == Some(p)
    }

    /// Reset an automatically selected custom paper to a standard preset on printer change.
    ///
    /// If the currently selected paper does not match any standard preset and `paper_overridden` is false,
    /// resets `paper` to 0 (the standard default preset) so printer A's custom paper does not
    /// carry over when switching to printer B. Also resets `paper_before_label` if it refers to
    /// an unoverridden custom paper. Explicit user overrides (`paper_overridden == true`) are preserved.
    pub fn reset_unoverridden_custom_paper(&mut self) {
        if !self.paper_overridden {
            if print::matching_paper(self.paper_size()).is_none() {
                self.paper = 0;
            }
            if let Some(idx) = self.paper_before_label {
                let is_custom = self.papers.get(idx).is_none_or(|(_, s)| print::matching_paper(*s).is_none());
                if is_custom {
                    self.paper_before_label = Some(0);
                }
            }
        }
    }

    /// Refresh `self.papers` with driver-reported media sizes, preserving the current selection.
    pub fn update_printer_papers(&mut self) {
        self.update_printer_papers_with(None);
    }

    /// Refresh `self.papers` with driver-reported media sizes from an optional source or the driver.
    pub fn update_printer_papers_with(&mut self, source: Option<&super::PrinterPapersSource>) {
        let detected = if let Some(ref printer) = self.printer {
            if let Some(source) = source { source(printer) } else { spool::printer_papers(printer) }
        } else {
            Vec::new()
        };
        self.apply_printer_papers(detected);
    }

    /// Apply driver-reported media sizes to `self.papers`, preserving the current selection.
    pub fn apply_printer_papers(&mut self, detected: Vec<(String, (f64, f64))>) {
        let custom_paper_idx = self.paper.checked_sub(self.papers.len());
        let before_label_custom = self.paper_before_label.and_then(|idx| idx.checked_sub(self.papers.len()));
        let before_label = if before_label_custom.is_some() { None } else { self.paper_before_label.and_then(|idx| self.papers.get(idx).cloned()) };
        let current_name = self.paper_name().to_string();
        let current_size = self.paper_size();
        let mut papers = default_papers();
        for (name, size) in detected {
            if !(size.0 >= 72.0 && size.1 >= 72.0 && size.0.is_finite() && size.1.is_finite()) {
                continue;
            }
            let norm = (size.0.min(size.1), size.0.max(size.1));
            if !papers.iter().any(|(_, s)| {
                let s_norm = (s.0.min(s.1), s.0.max(s.1));
                (s_norm.0 - norm.0).abs() <= 0.5 && (s_norm.1 - norm.1).abs() <= 0.5
            }) {
                papers.push((name, size));
            }
        }
        self.papers = papers;
        if let Some(c_idx) = custom_paper_idx {
            if c_idx < self.custom_papers.len() {
                self.paper = self.papers.len() + c_idx;
            } else {
                self.paper = 0;
            }
        } else if let Some(pos) =
            self.papers.iter().position(|(n, s)| n == &current_name && (s.0 - current_size.0).abs() <= 0.5 && (s.1 - current_size.1).abs() <= 0.5)
        {
            self.paper = pos;
        } else if let Some(pos) = self.papers.iter().position(|(_, s)| (s.0 - current_size.0).abs() <= 0.5 && (s.1 - current_size.1).abs() <= 0.5) {
            self.paper = pos;
        } else {
            self.papers.push((current_name, current_size));
            self.paper = self.papers.len() - 1;
        }
        if let Some(c_idx) = before_label_custom {
            if c_idx < self.custom_papers.len() {
                self.paper_before_label = Some(self.papers.len() + c_idx);
            } else {
                self.paper_before_label = None;
            }
        } else {
            self.paper_before_label = before_label.map(|(name, size)| {
                if let Some(pos) = self.papers.iter().position(|(n, s)| n == &name && (s.0 - size.0).abs() <= 0.5 && (s.1 - size.1).abs() <= 0.5) {
                    pos
                } else if let Some(pos) = self.papers.iter().position(|(_, s)| (s.0 - size.0).abs() <= 0.5 && (s.1 - size.1).abs() <= 0.5) {
                    pos
                } else {
                    self.papers.push((name, size));
                    self.papers.len() - 1
                }
            });
        }
    }

    /// Auto-select the printer's configured default paper (from DEVMODE / driver settings).
    pub fn auto_select_default_paper(&mut self) {
        self.auto_select_default_paper_with(None);
    }

    /// Auto-select the printer's default paper using an optional source (or DEVMODE / driver settings).
    pub fn auto_select_default_paper_with(&mut self, source: Option<&super::DefaultPaperSource>) {
        if let Some(ref printer) = self.printer {
            let detected = if let Some(source) = source { source(printer) } else { spool::printer_default_paper(printer) };
            self.apply_default_paper(detected);
        }
    }

    /// Apply the detected default paper.
    pub fn apply_default_paper(&mut self, detected: Option<(String, (f64, f64))>) {
        if let Some((name, size)) = detected
            && let Some(pos) = self.find_or_add_paper(name, size)
        {
            if self.handling == Handling::Label {
                if !self.paper_overridden {
                    self.paper_before_label = Some(pos);
                }
            } else {
                self.paper = pos;
            }
        }
    }

    /// Locate `(name, size)` in `self.papers`, or append it if missing. Returns the paper index.
    pub fn find_or_add_paper(&mut self, name: String, size: (f64, f64)) -> Option<usize> {
        if !(size.0 >= 72.0 && size.1 >= 72.0 && size.0.is_finite() && size.1.is_finite()) {
            return None;
        }
        if let Some(pos) = print::matching_paper(size) {
            Some(pos)
        } else if !name.is_empty() {
            let norm = (size.0.min(size.1), size.0.max(size.1));
            if let Some(pos) = self.papers.iter().position(|(n, s)| {
                n.eq_ignore_ascii_case(&name) && {
                    let s_norm = (s.0.min(s.1), s.0.max(s.1));
                    (s_norm.0 - norm.0).abs() <= 1.0 && (s_norm.1 - norm.1).abs() <= 1.0
                }
            }) {
                Some(pos)
            } else if let Some(pos) = self.matching_paper(size) {
                Some(pos)
            } else {
                self.papers.push((name, size));
                Some(self.papers.len() - 1)
            }
        } else if let Some(pos) = self.matching_paper(size) {
            Some(pos)
        } else {
            let custom_name = format!("{:.1} x {:.1} pt", size.0, size.1);
            self.papers.push((custom_name, size));
            Some(self.papers.len() - 1)
        }
    }

    /// Apply paper size and orientation chosen in printer properties or page setup.
    pub fn apply_driver_paper(&mut self, name: String, size: (f64, f64)) {
        if let Some(pos) = self.find_or_add_paper(name, size) {
            self.paper_overridden = true;
            self.paper = pos;
            if size.0 > size.1 {
                self.orientation = Orientation::Landscape;
            } else if size.1 > size.0 {
                self.orientation = Orientation::Portrait;
            }
        }
    }

    /// Choose Page Sizing & Handling. Label loads label stock and remembers the paper it
    /// replaced; leaving Label gives that paper back, unless another one was picked meanwhile.
    pub fn set_handling(&mut self, handling: Handling) {
        let leaving_label = self.handling == Handling::Label && handling != Handling::Label;
        self.handling = handling;
        self.sheet = 0;
        if handling == Handling::Label {
            // A label goes on label stock.
            if self.paper != print::LABEL_PAPER {
                self.paper_before_label = Some(self.paper);
                self.paper = print::LABEL_PAPER;
            }
        } else if leaving_label
            && let Some(paper) = self.paper_before_label.take()
            && self.paper == print::LABEL_PAPER
        {
            self.paper = paper;
        }
    }

    /// Remember this draft's paper, sizing, two-sided and Reverse pages choices for its printer,
    /// after printing to it (#2001). Save as PDF has none to remember.
    pub fn remember_setup(&mut self) {
        let Some(printer) = self.printer.clone() else { return };
        // Label's stock is that job's; the printer keeps the paper Label replaced.
        let paper = if self.handling == Handling::Label { self.paper_before_label.unwrap_or(self.paper) } else { self.paper };
        // By name, so a custom paper is found again however the list changes.
        let setup = PrinterSetup {
            paper: self.paper_name_at(paper).to_string(),
            size: self.size,
            custom_scale: self.custom_scale,
            duplex: self.duplex,
            reverse: self.reverse,
        };
        setups::record(&mut self.setups, &printer, setup);
    }

    /// Bring back what the chosen printer was last printed with, when it has been printed to
    /// (#2001); a printer never printed to keeps the dialog's choices, except that it prints
    /// in order: Reverse pages is the printer's own, so it doesn't follow the last printer to
    /// the next. While Label holds the label stock, the printer's paper is what leaving Label
    /// gives back. A custom paper taken off the list since leaves the paper as it is.
    pub fn apply_setup(&mut self) {
        self.reverse = self.remembered_reverse();
        let Some(printer) = self.printer.as_deref() else { return };
        let Some(setup) = self.setups.iter().find(|(name, _)| name == printer).map(|(_, s)| s.clone()) else { return };
        self.size = setup.size;
        self.custom_scale = setup.custom_scale;
        self.duplex = setup.duplex;
        if let Some(paper) = self.paper_index(&setup.paper) {
            if self.handling == Handling::Label {
                self.paper_before_label = Some(paper);
            } else {
                self.paper = paper;
            }
            // The paper this printer was last printed on is a choice, as one made in the dialog:
            // the driver's default paper, read in the background (#5861), must not replace it.
            self.paper_overridden = true;
        }
        self.sheet = 0;
    }

    /// Bring back only Reverse pages, for a dialog that opens on the printer it had last time:
    /// the other remembered choices carry over from the session, but this one starts over with
    /// each job, so the printer's own is what it opens with.
    pub fn apply_setup_reverse(&mut self) {
        self.reverse = self.remembered_reverse();
    }

    /// Whether the chosen printer was last printed with its pages reversed. A printer never
    /// printed to, and Save as PDF, print in order.
    fn remembered_reverse(&self) -> bool {
        let Some(printer) = self.printer.as_deref() else { return false };
        self.setups.iter().any(|(name, setup)| name == printer && setup.reverse)
    }

    /// The printer printed to last, while `printers` still lists it (#2001).
    pub fn last_printer<'a>(&self, printers: &'a [craft::print::ui::Printer]) -> Option<&'a craft::print::ui::Printer> {
        let (last, _) = self.setups.first()?;
        printers.iter().find(|p| p.name == *last)
    }

    /// The engine settings for this draft (page count and labels from the document).
    pub fn settings(&self, count: usize, labels: &[String]) -> Result<print::Settings, String> {
        let size = Layout::Size(match self.size {
            SizeMode::Custom(_) => SizeMode::Custom(self.custom_scale),
            m => m,
        });
        let paper = self.paper_size();
        let raster = self.raster();
        // A selected area prints alone, its one page sized like a page of its own: Size is its
        // only handling (the dialog offers no other while it is chosen).
        if self.which == Which::Area {
            let Some((page, area)) = self.area.filter(|(p, _)| *p < count) else {
                return Err("The selected area is no longer on a page of this document.".into());
            };
            return Ok(print::Settings {
                pages: vec![page],
                paper,
                orientation: self.orientation,
                layout: size,
                content: self.content,
                raster,
                crops: Vec::new(),
                area: Some(area),
            });
        }
        if self.cut_and_stack() && matches!(self.chosen_duplex(), Some(spool::Duplex::LongEdge | spool::Duplex::ShortEdge)) {
            return Err("Cut and stack needs Two-sided: Off. Print single-sided sheets.".into());
        }
        let range = match self.which {
            Which::All | Which::Selected | Which::Current | Which::Area => None,
            Which::Range => Some(self.range.clone()),
        };
        // Selected and Current are positions, not a typed range: a range would read numbers as
        // page labels first.
        let pages = match self.which {
            Which::Selected => print::select_listed(count, &self.selected, self.subset, self.reverse),
            Which::Current => print::select_listed(count, &[self.current_page], self.subset, self.reverse),
            Which::All | Which::Range | Which::Area => print::select_pages(count, range.as_deref(), labels, self.subset, self.reverse),
        }
        // What the person got wrong about what to print is said in their language: the engine hands
        // the wording over whole and the page numbers apart from it.
        .map_err(|e| e.said(&crate::i18n::words))?;
        let layout = match self.handling {
            Handling::Size => size,
            Handling::Multiple => {
                let grid = if self.custom_grid {
                    Layout::grid(self.cols, self.rows).ok_or_else(|| tl!("Columns and rows must each be 1 to 99.").to_string())?
                } else {
                    Layout::multiple(self.per_sheet)
                };
                match grid {
                    Layout::Multiple { cols, rows, per_sheet, custom, .. } => {
                        Layout::Multiple { cols, rows, per_sheet, order: self.order, border: self.border, auto_rotate: self.auto_rotate, custom }
                    }
                    other => other,
                }
            }
            Handling::Booklet => Layout::Booklet { subset: self.booklet_subset, binding: self.binding, creep: self.creep },
            Handling::Poster => Layout::Poster { scale: self.poster_scale, overlap: self.overlap, cut_marks: self.cut_marks },
            Handling::Label => Layout::Label { flip: self.label_flip },
        };
        Ok(print::Settings {
            pages,
            paper,
            orientation: self.orientation,
            layout,
            content: self.content,
            raster: self.raster(),
            crops: self.crops.clone(),
            area: None,
        })
    }

    /// The preset `name` described from this dialog's choices: its base groups are the ones the
    /// dialog shows, so saving a preset saves what printing now would print; copies and the
    /// pages to print are the job's and are not part of it.
    pub fn preset_from_dialog(&self, name: &str, rules: Vec<print::PresetRule>) -> print::Preset {
        print::Preset {
            name: name.trim().to_owned(),
            paper: Some(self.paper_name().to_owned()),
            orientation: Some(self.orientation),
            size: Some(print::SaveSize::from_mode(self.size)),
            layout: print::SaveLayout::from_layout(&self.chosen_layout()),
            duplex: Some(self.duplex),
            grayscale: Some(self.grayscale),
            collate: Some(self.collate),
            content: Some(self.content),
            reverse: Some(self.reverse),
            rules,
        }
    }

    /// The layout the handling tab describes, as [`PrintDraft::settings`] builds it.
    fn chosen_layout(&self) -> print::Layout {
        match self.handling {
            Handling::Size => print::Layout::Size(self.size),
            Handling::Multiple => {
                // A custom grid is `grid`'s answer, which is `None` for a grid the dialog cannot
                // lay out; a predefined count is always a layout.
                let grid = if self.custom_grid {
                    print::Layout::grid(self.cols, self.rows)
                } else {
                    Some(print::Layout::multiple(self.per_sheet))
                };
                match grid {
                    Some(print::Layout::Multiple { cols, rows, per_sheet, custom, .. }) => print::Layout::Multiple {
                        cols,
                        rows,
                        per_sheet,
                        order: self.order,
                        border: self.border,
                        auto_rotate: self.auto_rotate,
                        custom,
                    },
                    // The settings row refuses a grid it can't lay out; a preset of it saves the count.
                    _ => print::Layout::multiple(self.per_sheet),
                }
            }
            Handling::Booklet => print::Layout::Booklet { subset: self.booklet_subset, binding: self.binding, creep: self.creep },
            Handling::Poster => print::Layout::Poster { scale: self.poster_scale, overlap: self.overlap, cut_marks: self.cut_marks },
            Handling::Label => print::Layout::Label { flip: self.label_flip },
        }
    }

    /// Save the preset described by `name` and `rules` (replacing one of that name) and answer its
    /// name; `None` when it has no name or nothing to say.
    pub fn save_preset(&mut self, name: &str, rules: Vec<print::PresetRule>) -> Option<String> {
        let preset = self.preset_from_dialog(name, rules);
        if preset.name.is_empty() || preset.is_empty() {
            return None;
        }
        self.presets.retain(|p| p.name != preset.name);
        self.presets.insert(0, preset.clone());
        self.presets.truncate(print::MAX_PRESETS);
        Some(preset.name)
    }

    /// Take the preset named `name` off the list.
    pub fn remove_preset(&mut self, name: &str) {
        self.presets.retain(|p| p.name != name);
    }

    /// Lay the preset's base groups over this dialog's choices: what Use does, so a preset's
    /// paper, sizing, two-sided and Comments & Forms are what printing shows.
    pub fn apply_preset(&mut self, preset: &print::Preset) {
        if let Some(name) = preset.paper.as_deref()
            && let Some(i) = self.paper_index(name)
        {
            self.paper = i;
            self.paper_overridden = true;
            if i == print::LABEL_PAPER && self.which != Which::Area {
                self.handling = Handling::Label;
            } else if self.handling == Handling::Label {
                self.handling = Handling::Size;
            }
        }
        if let Some(o) = preset.orientation {
            self.orientation = o;
        }
        // The base's sizing and handling: a preset that names a layout prints that layout; one
        // that names only a size prints a plain page at it.
        if preset.size.is_some() || preset.layout.is_some() {
            self.set_handling(Handling::Size);
        }
        if let Some(size) = preset.size {
            self.size = size.to_mode();
            if let print::SizeMode::Custom(p) = self.size {
                self.custom_scale = p;
            }
        }
        if let Some(layout) = &preset.layout {
            self.set_handling(match layout {
                print::SaveLayout::Multiple { .. } => Handling::Multiple,
                print::SaveLayout::Booklet { .. } => Handling::Booklet,
                print::SaveLayout::Poster { .. } => Handling::Poster,
                print::SaveLayout::Label { .. } => Handling::Label,
            });
            match layout {
                print::SaveLayout::Multiple { cols, rows, per_sheet, order, border, auto_rotate, custom } => {
                    self.custom_grid = *custom;
                    self.cols = *cols;
                    self.rows = *rows;
                    self.per_sheet = *per_sheet;
                    self.order = *order;
                    self.border = *border;
                    self.auto_rotate = *auto_rotate;
                }
                print::SaveLayout::Booklet { subset, binding, creep } => {
                    self.booklet_subset = *subset;
                    self.binding = *binding;
                    self.creep = *creep;
                }
                print::SaveLayout::Poster { scale, overlap, cut_marks } => {
                    self.poster_scale = *scale;
                    self.overlap = *overlap;
                    self.cut_marks = *cut_marks;
                }
                print::SaveLayout::Label { flip } => self.label_flip = *flip,
            }
        }
        if let Some(g) = preset.grayscale {
            self.grayscale = g;
        }
        if let Some(c) = preset.collate {
            self.collate = c;
        }
        if let Some(content) = preset.content {
            self.content = content;
        }
        if let Some(d) = preset.duplex {
            self.duplex = d;
        }
        if let Some(reverse) = preset.reverse {
            self.reverse = reverse;
        }
        self.preset_pick = Some(preset.name.clone());
    }

    /// The preset named `name`.
    pub fn preset(&self, name: &str) -> Option<&print::Preset> {
        self.presets.iter().find(|p| p.name == name)
    }

    /// The custom papers as the preset reader looks papers up by name.
    pub fn papers_by_name(&self) -> Vec<(String, (f64, f64))> {
        self.custom_papers.iter().map(|p| (p.name.clone(), (p.width, p.height))).collect()
    }

    /// Print as image: pictures at the chosen resolution, grey when grayscale is asked for.
    fn raster(&self) -> Option<print::Raster> {
        self.as_image.then_some(print::Raster { dpi: self.dpi, grayscale: self.grayscale, colour: None })
    }

    /// Whether multiple pages per sheet should be cut and stacked into sorted piles.
    fn cut_and_stack(&self) -> bool {
        self.handling == Handling::Multiple && self.order == PageOrder::CutStack
    }

    /// Whether the chosen printer's driver takes two-sided settings from other programs:
    /// `Some(false)` for one that keeps its own (no two-sided printing, or only manual two-sided in
    /// its Properties); `None` when unknown, and for Save as PDF. The printer list says when it
    /// knows; on Windows it lists the queues without asking their drivers (#3554), and the answer
    /// for the printer picked arrives in [`PrintDraft::two_sided`].
    pub fn printer_two_sided(&self) -> Option<bool> {
        self.two_sided.get(self.printer.as_ref()?).copied().flatten()
    }

    /// The Two-sided choice as the chosen printer can take it: long or short edge is left out for
    /// a printer whose driver doesn't take two-sided settings from other programs, so its own
    /// setting applies instead of the job being refused (#3208). Off and the printer's default
    /// stay as chosen: one-sided is accepted by every driver.
    fn chosen_duplex(&self) -> Option<spool::Duplex> {
        match self.duplex {
            Some(spool::Duplex::LongEdge | spool::Duplex::ShortEdge) if self.printer_two_sided() == Some(false) => None,
            chosen => chosen,
        }
    }

    /// The spooler job for this print: the dialog's copies, two-sided and colour settings, the
    /// driver options changed from the printer's defaults, and the chosen paper.
    pub fn job(&self, title: &str) -> spool::Job {
        self.job_like(title, self.grayscale, self.raster().as_ref(), self.chosen_duplex())
    }

    /// A job for one part of a preset's print (#8554 (e)): the part's own colour and pictures
    /// decide grey, everything else follows the job's choices. `grayscale` is the part's, or the
    /// dialog's when the part leaves colour to it.
    pub fn job_for(&self, title: &str, grayscale: Option<bool>, raster: Option<&print::Raster>) -> spool::Job {
        let grayscale = grayscale.unwrap_or(self.grayscale);
        self.job_like(title, grayscale, raster, self.chosen_duplex())
    }

    /// The job's choices with `grayscale`, the pages' `raster` and `duplex` as the part decided them.
    fn job_like(&self, title: &str, grayscale: bool, raster: Option<&print::Raster>, duplex: Option<spool::Duplex>) -> spool::Job {
        spool::Job {
            printer: self.printer.clone(),
            copies: self.copies.max(1),
            collate: self.collate,
            // Cut and stack needs single-sided sheets, whatever the printer's default; a booklet
            // decides two-sided itself (#2707), as far as the driver takes it (#5772), leaving the
            // Two-sided choice as it was.
            duplex: if self.cut_and_stack() {
                Some(spool::Duplex::Off)
            } else if self.handling == Handling::Booklet {
                print::booklet_job_duplex(self.booklet_subset, self.printer_two_sided())
            } else {
                duplex
            },
            scaling: spool::Scaling::Exact,
            grayscale: print::driver_needs_grayscale(grayscale, raster),
            // Set when the copy sent is made grey (`spooler_copy`, #5806).
            grey_pages: false,
            title: title.to_string(),
            // Only for the printer the options were read from.
            options: match (&self.printer, &self.driver_options) {
                (Some(p), Some((read_for, _))) if p == read_for => self.driver_choices.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
                _ => Vec::new(),
            }
            .into_iter()
            // The sheet the PDF was laid out on, not the queue's default paper.
            // A user's custom label is not a keyword from the driver's media catalog.
            .chain(Some(print::paper_media_option((!self.paper_is_custom()).then(|| self.paper_name()).as_deref(), self.paper_size())))
            .collect(),
            driver_settings: None,
        }
    }
}

/// One run of pages (0-based) printed black and white, `None` for an empty run.
fn gray_rule(run: &[usize]) -> Option<print::PresetRule> {
    let (first, last) = (run.first().copied()?, run.last().copied()?);
    Some(print::PresetRule {
        pages: Some(print::PageRange { text: pages_runs(&[first, last]) }),
        grayscale: Some(true),
        ..print::PresetRule::default()
    })
}

/// `pages` (0-based, in page order) as Pages reads them back: runs of numbers, `1-3, 5`.
fn pages_runs(pages: &[usize]) -> String {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for &p in pages {
        match runs.last_mut() {
            Some((_, end)) if *end + 1 == p => *end = p,
            _ => runs.push((p, p)),
        }
    }
    runs.iter()
        .map(|(a, b)| if a == b { (a + 1).to_string() } else { format!("{}-{}", a + 1, b + 1) })
        .collect::<Vec<_>>()
        .join(", ")
}
