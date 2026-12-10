//! Saved print layouts ("print presets", #8554 (e)): everything the Print dialog's base groups
//! hold, plus rules that set some pages apart — "pages 2–3 in black and white", "page 5 on A3,
//! the rest on A4" — saved under a name so the next run of the same batch prints the same way.
//!
//! The dialog's own choices stay the base of a job: a preset names the ones it saves (paper,
//! orientation, sizing, scale, two-sided, black and white, collate, Comments & Forms, reverse)
//! and leaves copies and the pages to print to the job, so printing a preset on a chapter prints
//! that chapter. `apply` lays the rules over the base and hands back the [`Settings`] the print
//! itself uses, with the pages the rules take out of it printed on their own, in the order they
//! print, as [`Part`]s.
//!
//! Nothing here reads a clock or the file system: a preset is plain data, serialized as JSON by
//! `to_json`/`from_json` so the settings file and an exported `.pdfcraft-print.json` carry the
//! same shape.

use crate::range::{Subset, select_pages};
use crate::settings::{Orientation, PAPERS, Raster};
use crate::spool::Duplex;
use crate::{Binding, BookletSubset, Content, Layout, PageOrder, Settings, SizeMode};

/// The base groups a preset can set, each left out when it is the dialog's own value (`None`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Preset {
    /// The name the preset is saved and listed under (shown in the dialog's Templates row).
    pub name: String,
    pub paper: Option<String>,
    pub orientation: Option<Orientation>,
    pub size: Option<SaveSize>,
    pub layout: Option<SaveLayout>,
    /// `None` leaves two-sided to the printer.
    pub duplex: Option<Option<Duplex>>,
    pub grayscale: Option<bool>,
    pub collate: Option<bool>,
    pub content: Option<Content>,
    pub reverse: Option<bool>,
    /// The exceptions, in the order they print among themselves; a page comes out as the first
    /// rule that names it.
    pub rules: Vec<PresetRule>,
}

/// A saved sizing choice: the mode and, for `Custom`, its percent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SaveSize {
    Fit,
    Actual,
    Shrink,
    Custom(f64),
}

impl SaveSize {
    pub fn to_mode(self) -> SizeMode {
        match self {
            SaveSize::Fit => SizeMode::Fit,
            SaveSize::Actual => SizeMode::Actual,
            SaveSize::Shrink => SizeMode::Shrink,
            SaveSize::Custom(p) => SizeMode::Custom(p),
        }
    }

    pub fn from_mode(mode: SizeMode) -> Self {
        match mode {
            SizeMode::Fit => SaveSize::Fit,
            SizeMode::Actual => SaveSize::Actual,
            SizeMode::Shrink => SaveSize::Shrink,
            SizeMode::Custom(p) => SaveSize::Custom(p),
        }
    }
}

/// A saved page layout, the Print dialog's other handling tabs.
#[derive(Clone, Debug, PartialEq)]
pub enum SaveLayout {
    Multiple { cols: usize, rows: usize, per_sheet: usize, order: PageOrder, border: bool, auto_rotate: bool, custom: bool },
    Booklet { subset: BookletSubset, binding: Binding, creep: f64 },
    Poster { scale: f64, overlap: f64, cut_marks: bool },
    Label { flip: bool },
}

impl SaveLayout {
    /// The layout as a preset saves it; `None` for [`Layout::Size`], which the preset's
    /// [`Preset::size`] keeps.
    pub fn from_layout(layout: &Layout) -> Option<Self> {
        Some(match layout {
            Layout::Size(_) => return None,
            Layout::Multiple { cols, rows, per_sheet, order, border, auto_rotate, custom } => SaveLayout::Multiple {
                cols: *cols,
                rows: *rows,
                per_sheet: *per_sheet,
                order: *order,
                border: *border,
                auto_rotate: *auto_rotate,
                custom: *custom,
            },
            Layout::Booklet { subset, binding, creep } => SaveLayout::Booklet { subset: *subset, binding: *binding, creep: *creep },
            Layout::Poster { scale, overlap, cut_marks } => SaveLayout::Poster { scale: *scale, overlap: *overlap, cut_marks: *cut_marks },
            Layout::Label { flip } => SaveLayout::Label { flip: *flip },
        })
    }

    pub fn to_layout(&self) -> Layout {
        match self {
            SaveLayout::Multiple { cols, rows, per_sheet, order, border, auto_rotate, custom } => Layout::Multiple {
                cols: *cols,
                rows: *rows,
                per_sheet: *per_sheet,
                order: *order,
                border: *border,
                auto_rotate: *auto_rotate,
                custom: *custom,
            },
            SaveLayout::Booklet { subset, binding, creep } => Layout::Booklet { subset: *subset, binding: *binding, creep: *creep },
            SaveLayout::Poster { scale, overlap, cut_marks } => Layout::Poster { scale: *scale, overlap: *overlap, cut_marks: *cut_marks },
            SaveLayout::Label { flip } => Layout::Label { flip: *flip },
        }
    }
}

/// A range of pages as a rule names it: the same text the Print dialog's Pages row takes ("2-3",
/// "5", "iv–v"), read against the document's labels.
#[derive(Clone, Debug, PartialEq)]
pub struct PageRange {
    pub text: String,
}

/// What makes one range of pages print differently from the preset's base.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PresetRule {
    /// The pages the rule names; `None` names every page, which is a base setting written as a
    /// rule and is kept for a preset that only carries rules.
    pub pages: Option<PageRange>,
    pub paper: Option<String>,
    pub orientation: Option<Orientation>,
    pub size: Option<SaveSize>,
    /// `None` leaves the color to the base; `Some(true)` is black and white.
    pub grayscale: Option<bool>,
    /// Print as image at the base's resolution, grey when the rule is grey.
    pub as_image: Option<bool>,
}

impl PresetRule {
    /// Whether the rule asks for nothing, so it can be dropped instead of saved.
    pub fn is_empty(&self) -> bool {
        self.paper.is_none()
            && self.orientation.is_none()
            && self.size.is_none()
            && self.grayscale.is_none()
            && self.as_image.is_none()
    }
}

/// One print job a preset makes of the document: the settings for its pages, which print in one
/// go. `settings.pages` names the pages in print order; `label` says what the run is, for the
/// notice when one fails ("pages 2–3").
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub label: String,
    pub settings: Settings,
    /// The colour this part prints in: the preset's, the rule's, or `None` for the job's own
    /// choice (the dialog's black-and-white switch, which the draft keeps apart from `settings`).
    pub grayscale: Option<bool>,
}

/// The name of the paper a preset names, or `None` when it names no paper this build knows: a
/// preset saved on a machine with a custom paper prints its rules' other settings on the
/// dialog's paper rather than refusing.
fn paper_size(name: &str) -> Option<(f64, f64)> {
    PAPERS.iter().find(|(n, _)| *n == name).map(|(_, s)| *s)
}

/// A rule's pages read into 0-based indices, in page order: the first rule that names a page owns
/// it. `count` is the document's pages, `labels` theirs.
fn rule_pages(rule: &PresetRule, count: usize, labels: &[String]) -> Result<Vec<usize>, crate::PrintError> {
    let pages = match &rule.pages {
        None => (0..count).collect(),
        Some(range) => select_pages(count, Some(range.text.as_str()), labels, Subset::All, false)?,
    };
    Ok(pages)
}

impl Preset {
    /// Whether the preset says anything at all (an empty preset is not worth saving). A rule that
    /// names only pages asks for nothing on its own: it prints its pages as the base would.
    pub fn is_empty(&self) -> bool {
        self.paper.is_none()
            && self.orientation.is_none()
            && self.size.is_none()
            && self.layout.is_none()
            && self.duplex.is_none()
            && self.grayscale.is_none()
            && self.collate.is_none()
            && self.content.is_none()
            && self.reverse.is_none()
            && self.rules.iter().all(PresetRule::is_empty)
    }

    /// The print parts `base` prints as under this preset: the preset's own settings laid over
    /// `base`, with each rule's pages taken out and printed on their own in the order the rules
    /// name them. `count` is the document's pages, `labels` theirs; the rules are read against
    /// them and a range the document has no page for is an error naming it.
    pub fn apply(&self, base: &Settings, count: usize, labels: &[String]) -> Result<Vec<Part>, crate::PrintError> {
        self.apply_with_papers(base, count, labels, &[])
    }

    /// [`Preset::apply`] with the custom papers the dialog keeps beside the standard ones, so a
    /// preset that names one prints at its size.
    pub fn apply_with_papers(
        &self,
        base: &Settings,
        count: usize,
        labels: &[String],
        customs: &[(String, (f64, f64))],
    ) -> Result<Vec<Part>, crate::PrintError> {
        // Only the pages this job prints are a rule's to take: a rule that names pages outside
        // the dialog's Pages row changes nothing, so nothing outside that row prints.
        let mut chosen = vec![false; count];
        for p in &base.pages {
            if let Some(slot) = chosen.get_mut(*p) {
                *slot = true;
            }
        }
        // Which rule owns each page, first rule first.
        let mut owner: Vec<Option<usize>> = vec![None; count];
        let mut framed: Vec<Vec<usize>> = Vec::with_capacity(self.rules.len());
        for (r, rule) in self.rules.iter().enumerate() {
            if rule.is_empty() {
                framed.push(Vec::new());
                continue;
            }
            let pages = rule_pages(rule, count, labels)?;
            let mut own = Vec::new();
            for p in pages {
                if p < count && chosen[p] && owner[p].is_none() {
                    owner[p] = Some(r);
                    own.push(p);
                }
            }
            framed.push(own);
        }
        // The base prints what no rule took, in the job's own order.
        let base_pages: Vec<usize> = base.pages.iter().copied().filter(|p| *p < count && owner[*p].is_none()).collect();
        let mut parts = Vec::new();
        if !base_pages.is_empty() {
            let settings = self.over_base(base, base_pages, customs);
            parts.push(Part { label: String::new(), settings, grayscale: self.grayscale });
        }
        for (r, pages) in framed.into_iter().enumerate() {
            if pages.is_empty() {
                continue;
            }
            // Reverse pages is the job's own choice and reverses every part, rules included; a
            // rule's pages are in page order otherwise.
            let mut pages: Vec<usize> = pages;
            if self.reverse == Some(true) {
                pages.reverse();
            }
            let settings = self.over_base(base, pages, customs);
            let settings = self.over_rule(&self.rules[r], settings, customs);
            let grayscale = self.rules[r].grayscale.or(self.grayscale);
            let label = self.rules[r].pages.as_ref().map(|r| r.text.clone()).unwrap_or_default();
            parts.push(Part { label, settings, grayscale });
        }
        Ok(parts)
    }

    /// `base` with the preset's own settings laid over it, printing `pages`.
    fn over_base(&self, base: &Settings, pages: Vec<usize>, customs: &[(String, (f64, f64))]) -> Settings {
        let mut s = base.clone();
        s.pages = pages;
        if let Some(name) = &self.paper
            && let Some(paper) = paper_named(name, customs)
        {
            s.paper = paper;
        }
        if let Some(o) = self.orientation {
            s.orientation = o;
        }
        if let Some(size) = self.size {
            s.layout = Layout::Size(size.to_mode());
        }
        // A saved handling (booklet, poster, multiple, labels) is the larger choice and wins over
        // the saved Size mode, which is what a plain Size layout saves.
        if let Some(layout) = &self.layout {
            s.layout = layout.to_layout();
        }
        if let Some(g) = self.grayscale {
            s.raster = raster_like(s.raster.as_ref(), g);
        }
        if let Some(content) = self.content {
            s.content = content;
        }
        s
    }

    /// `settings` with one rule's own settings laid over it.
    fn over_rule(&self, rule: &PresetRule, mut settings: Settings, customs: &[(String, (f64, f64))]) -> Settings {
        if let Some(name) = &rule.paper
            && let Some(paper) = paper_named(name, customs)
        {
            settings.paper = paper;
        }
        if let Some(o) = rule.orientation {
            settings.orientation = o;
        }
        if let Some(size) = rule.size
            && matches!(settings.layout, Layout::Size(_))
        {
            settings.layout = Layout::Size(size.to_mode());
        }
        // A rule says the colour of its own pages: black and white, or colour back on a grey job.
        if let Some(g) = rule.grayscale {
            settings.raster = raster_like(settings.raster.as_ref(), g);
        }
        if rule.as_image == Some(true) && settings.raster.is_none() {
            settings.raster = Some(Raster::default());
        }
        settings
    }
}

/// A job's raster choice (Print as image) with `grayscale` set: grey needs pictures, so Print as
/// image is switched on for grey pages where the job itself doesn't print them.
fn raster_like(raster: Option<&Raster>, grayscale: bool) -> Option<Raster> {
    match (raster, grayscale) {
        (Some(r), _) => Some(Raster { grayscale, ..r.clone() }),
        (None, true) => Some(Raster { grayscale: true, ..Raster::default() }),
        (None, false) => None,
    }
}

/// A paper name this build knows, for the dialog's own check before saving a name: a custom one
/// the dialog keeps is added to `customs` as its `(name, (width, height))`.
pub fn paper_named(name: &str, customs: &[(String, (f64, f64))]) -> Option<(f64, f64)> {
    paper_size(name).or_else(|| customs.iter().find(|(n, _)| n == name).map(|(_, size)| *size))
}

/// Most presets kept: a long-gone one shouldn't stay forever, and settings are untrusted input.
pub const MAX_PRESETS: usize = 40;
/// A longer preset name is refused (it is shown in one row).
pub const MAX_NAME: usize = 80;

mod json {
    //! The preset as JSON: the shape the settings file keeps and a `.pdfcraft-print.json` export
    //! carries. Names, not numbers, for every choice (as `crate::names` does), so a file reads
    //! like the dialog and a change of the enums needs no version.

    use super::*;
    use crate::names;
    // What the JSON maps, spelled out rather than left to `use super::*`: the glob brings in what
    // this module makes public, and these are names the module imports.
    use crate::{BookletSubset, MAX_CREEP, MAX_GRID, PageOrder, SaveSize};

    fn opt<T: Into<serde_json::Value>>(v: Option<T>) -> serde_json::Value {
        v.map_or(serde_json::Value::Null, Into::into)
    }

    fn size(v: SaveSize) -> serde_json::Value {
        match v {
            SaveSize::Custom(p) => serde_json::json!({"mode": "custom", "percent": p}),
            other => serde_json::json!({"mode": names::size_mode(other.to_mode())}),
        }
    }

    fn parse_size(v: &serde_json::Value) -> Option<SaveSize> {
        let mode = v.get("mode")?.as_str()?;
        match mode {
            "custom" => {
                let p = v.get("percent")?.as_f64()?;
                (p.is_finite() && (1.0..=1000.0).contains(&p)).then_some(SaveSize::Custom(p))
            }
            name => match names::parse_size_mode(name, 100.0)? {
                SizeMode::Custom(_) => None,
                m => Some(SaveSize::from_mode(m)),
            },
        }
    }

    fn layout(v: &SaveLayout) -> serde_json::Value {
        match v {
            SaveLayout::Multiple { cols, rows, per_sheet, order, border, auto_rotate, custom } => serde_json::json!({
                "kind": "multiple",
                "cols": cols,
                "rows": rows,
                "per_sheet": per_sheet,
                "order": order_name(*order),
                "border": border,
                "auto_rotate": auto_rotate,
                "custom": custom,
            }),
            SaveLayout::Booklet { subset, binding, creep } => serde_json::json!({
                "kind": "booklet",
                "subset": booklet_name(*subset),
                "binding": names::binding(*binding),
                "creep": creep,
            }),
            SaveLayout::Poster { scale, overlap, cut_marks } => {
                serde_json::json!({"kind": "poster", "scale": scale, "overlap": overlap, "cut_marks": cut_marks})
            }
            SaveLayout::Label { flip } => serde_json::json!({"kind": "label", "flip": flip}),
        }
    }

    fn order_name(order: PageOrder) -> &'static str {
        match order {
            PageOrder::Horizontal => "horizontal",
            PageOrder::HorizontalReversed => "horizontal-reversed",
            PageOrder::Vertical => "vertical",
            PageOrder::VerticalReversed => "vertical-reversed",
            PageOrder::CutStack => "cut-stack",
        }
    }

    fn parse_order(name: &str) -> Option<PageOrder> {
        Some(match name {
            "horizontal" => PageOrder::Horizontal,
            "horizontal-reversed" => PageOrder::HorizontalReversed,
            "vertical" => PageOrder::Vertical,
            "vertical-reversed" => PageOrder::VerticalReversed,
            "cut-stack" => PageOrder::CutStack,
            _ => return None,
        })
    }

    fn booklet_name(subset: BookletSubset) -> &'static str {
        match subset {
            BookletSubset::BothSides => "both",
            BookletSubset::FrontOnly => "front",
            BookletSubset::BackOnly => "back",
        }
    }

    fn parse_booklet(name: &str) -> Option<BookletSubset> {
        Some(match name {
            "both" => BookletSubset::BothSides,
            "front" => BookletSubset::FrontOnly,
            "back" => BookletSubset::BackOnly,
            _ => return None,
        })
    }

    fn positive(v: &serde_json::Value, key: &str, low: f64, high: f64) -> Option<f64> {
        v.get(key)?.as_f64().filter(|n| n.is_finite() && (*n >= low && *n <= high))
    }

    fn parse_layout(v: &serde_json::Value) -> Option<SaveLayout> {
        let grid = |n: usize| (1..=MAX_GRID).contains(&n);
        Some(match v.get("kind")?.as_str()? {
            "multiple" => {
                let n = |key: &str| usize::try_from(v.get(key)?.as_u64()?).ok();
                let (cols, rows) = (n("cols")?, n("rows")?);
                if !(grid(cols) && grid(rows)) {
                    return None;
                }
                SaveLayout::Multiple {
                    cols,
                    rows,
                    per_sheet: usize::try_from(v.get("per_sheet")?.as_u64()?).ok().filter(|p| (1..=cols * rows).contains(p))?,
                    order: parse_order(v.get("order")?.as_str()?)?,
                    border: v.get("border")?.as_bool()?,
                    auto_rotate: v.get("auto_rotate")?.as_bool()?,
                    custom: v.get("custom")?.as_bool()?,
                }
            }
            "booklet" => SaveLayout::Booklet {
                subset: parse_booklet(v.get("subset")?.as_str()?)?,
                binding: names::parse_binding(v.get("binding")?.as_str()?)?,
                creep: v.get("creep")?.as_f64().filter(|c| c.is_finite() && (0.0..=MAX_CREEP).contains(c))?,
            },
            "poster" => SaveLayout::Poster {
                scale: positive(v, "scale", 1.0, 1000.0)?,
                overlap: positive(v, "overlap", 0.0, 1_000.0)?,
                cut_marks: v.get("cut_marks")?.as_bool()?,
            },
            "label" => SaveLayout::Label { flip: v.get("flip")?.as_bool()? },
            _ => return None,
        })
    }

    fn rule(v: &PresetRule) -> serde_json::Value {
        serde_json::json!({
            "pages": opt(v.pages.as_ref().map(|p| p.text.clone())),
            "paper": opt(v.paper.clone()),
            "orientation": opt(v.orientation.map(names::orientation)),
            "size": v.size.map(size),
            "grayscale": opt(v.grayscale),
            "as_image": opt(v.as_image),
        })
    }

    fn parse_rule(v: &serde_json::Value) -> Option<PresetRule> {
        let text = |key: &str| v.get(key).and_then(|x| x.as_str()).map(str::to_owned);
        let flag = |key: &str| v.get(key).and_then(|x| x.as_bool());
        let rule = PresetRule {
            pages: text("pages").filter(|p| !p.trim().is_empty()).map(|text| PageRange { text }),
            paper: text("paper"),
            orientation: match text("orientation") {
                Some(o) => Some(names::parse_orientation(&o)?),
                None => None,
            },
            size: match v.get("size").filter(|s| !s.is_null()) {
                Some(s) => Some(parse_size(s)?),
                None => None,
            },
            grayscale: flag("grayscale"),
            as_image: flag("as_image"),
        };
        // A rule that names no pages sets the base for the whole run: kept, but only if it says
        // something; an empty rule is dropped so it never owns a page.
        if rule.is_empty() { None } else { Some(rule) }
    }

    /// The preset as JSON, its choices by name.
    pub fn to(v: &Preset) -> serde_json::Value {
        serde_json::json!({
            "name": v.name,
            "paper": opt(v.paper.clone()),
            "orientation": opt(v.orientation.map(names::orientation)),
            "size": v.size.map(size),
            "layout": v.layout.as_ref().map(layout),
            "duplex": match v.duplex {
                None => serde_json::Value::Null,
                Some(d) => serde_json::Value::String(names::duplex(d).to_owned()),
            },
            "grayscale": opt(v.grayscale),
            "collate": opt(v.collate),
            "content": opt(v.content.map(names::content)),
            "reverse": opt(v.reverse),
            "rules": v.rules.iter().map(rule).collect::<Vec<_>>(),
        })
    }

    /// A preset read back; `None` when the value isn't one this build understands (a saved preset
    /// half read would print the wrong thing, so it is skipped whole).
    pub fn from(v: &serde_json::Value) -> Option<Preset> {
        let text = |key: &str| v.get(key).and_then(|x| x.as_str()).map(str::to_owned);
        let flag = |key: &str| v.get(key).and_then(|x| x.as_bool());
        let name = text("name").map(|n| n.trim().to_owned()).filter(|n| !n.is_empty())?;
        if name.chars().count() > MAX_NAME {
            return None;
        }
        let duplex = match v.get("duplex") {
            None | Some(serde_json::Value::Null) => Some(None),
            Some(serde_json::Value::String(d)) => names::parse_duplex(d),
            Some(_) => None,
        }?;
        Some(Preset {
            name,
            paper: text("paper"),
            orientation: match text("orientation") {
                Some(o) => Some(names::parse_orientation(&o)?),
                None => None,
            },
            size: match v.get("size").filter(|s| !s.is_null()) {
                Some(s) => Some(parse_size(s)?),
                None => None,
            },
            layout: match v.get("layout").filter(|l| !l.is_null()) {
                Some(l) => Some(parse_layout(l)?),
                None => None,
            },
            duplex: Some(duplex),
            grayscale: flag("grayscale"),
            collate: flag("collate"),
            content: match text("content") {
                Some(c) => Some(names::parse_content(&c)?),
                None => None,
            },
            reverse: flag("reverse"),
            rules: v.get("rules").and_then(|r| r.as_array()).map(|rs| rs.iter().filter_map(parse_rule).collect()).unwrap_or_default(),
        })
    }
}

/// The presets as the settings file keeps them: a JSON list, [`MAX_PRESETS`] long.
pub fn to_json(presets: &[Preset]) -> serde_json::Value {
    serde_json::Value::Array(presets.iter().take(MAX_PRESETS).map(json::to).collect())
}

/// The presets read back: entries this build can't read are skipped whole, and a repeated name
/// keeps the first (the list is a menu, so two entries of one name would be a bug).
pub fn from_json(v: &serde_json::Value) -> Option<Vec<Preset>> {
    let mut out: Vec<Preset> = Vec::new();
    for entry in v.as_array()?.iter() {
        if out.len() >= MAX_PRESETS {
            break;
        }
        if let Some(p) = json::from(entry)
            && out.iter().all(|q| q.name != p.name)
        {
            out.push(p);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A4 and A3 presets name the standard papers; labels are the document's.
    fn labels(n: usize) -> Vec<String> {
        (1..=n).map(|i| i.to_string()).collect()
    }

    fn base(n: usize) -> Settings {
        Settings { pages: (0..n).collect(), ..Settings::default() }
    }

    fn preset(rules: Vec<PresetRule>) -> Preset {
        Preset { name: "Raport".into(), paper: Some("A4".into()), grayscale: Some(false), rules, ..Preset::default() }
    }

    fn rule(text: Option<&str>, rest: impl FnOnce(&mut PresetRule)) -> PresetRule {
        let mut r = PresetRule { pages: text.map(|t| PageRange { text: t.into() }), ..PresetRule::default() };
        rest(&mut r);
        r
    }

    /// #8554: pages 2–3 come out black and white, page 5 on A3, the rest as the base prints.
    #[test]
    fn a_rule_takes_its_pages_out_of_the_job_and_sets_them_apart() {
        let p = preset(vec![
            rule(Some("2-3"), |r| r.grayscale = Some(true)),
            rule(Some("5"), |r| r.paper = Some("A3".into())),
        ]);
        let parts = p.apply(&base(6), 6, &labels(6)).unwrap();
        assert_eq!(parts.len(), 3);
        // The rest first, in the job's order, then each rule's pages in page order.
        assert_eq!(parts[0].settings.pages, [0, 3, 5]);
        assert_eq!(parts[0].settings.paper, PAPERS[4].1, "A4");
        assert_eq!(parts[0].settings.raster, None, "colour");
        assert_eq!(parts[0].grayscale, Some(false), "the preset's colour");
        assert_eq!(parts[1].label, "2-3");
        assert_eq!(parts[1].settings.pages, [1, 2]);
        assert_eq!(parts[1].settings.raster.as_ref().map(|r| r.grayscale), Some(true), "black and white");
        assert_eq!(parts[1].grayscale, Some(true));
        assert_eq!(parts[2].settings.pages, [4]);
        assert_eq!(parts[2].settings.paper, PAPERS[3].1, "A3");
    }

    /// A page belongs to the first rule that names it, so overlapping ranges never print twice.
    #[test]
    fn the_first_rule_naming_a_page_owns_it() {
        let p = preset(vec![
            rule(Some("1-3"), |r| r.grayscale = Some(true)),
            rule(Some("2-4"), |r| r.paper = Some("A3".into())),
        ]);
        let parts = p.apply(&base(5), 5, &labels(5)).unwrap();
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0].settings.pages, [4], "page 5 belongs to no rule");
        assert_eq!(parts[1].settings.pages, [0, 1, 2]);
        assert_eq!(parts[2].settings.pages, [3], "page 4, the only one left to the second rule");
    }

    /// A rule naming every page leaves no base part; a rule with nothing to say owns nothing.
    #[test]
    fn rules_that_take_everything_or_nothing() {
        let all = preset(vec![rule(None, |r| r.grayscale = Some(true))]);
        let parts = all.apply(&base(3), 3, &labels(3)).unwrap();
        assert_eq!(parts.len(), 1, "no base part");
        assert_eq!(parts[0].settings.pages, [0, 1, 2]);
        assert_eq!(parts[0].label, "");
        let nothing = preset(vec![PresetRule::default()]);
        let parts = nothing.apply(&base(3), 3, &labels(3)).unwrap();
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].settings.pages, [0, 1, 2]);
    }

    /// A page range no page of the document has is refused, naming it.
    #[test]
    fn a_rule_past_the_last_page_is_refused() {
        let p = preset(vec![rule(Some("9"), |r| r.grayscale = Some(true))]);
        assert!(p.apply(&base(3), 3, &labels(3)).is_err());
    }

    /// Reverse pages reverses the base and each rule's pages; a rule reads in page order
    /// otherwise, whatever the job's order is.
    #[test]
    fn reverse_applies_to_the_base_and_the_rules_read_in_order() {
        let mut p = preset(vec![rule(Some("1-2"), |r| r.grayscale = Some(true))]);
        p.reverse = Some(true);
        let mut b = base(4);
        b.pages = vec![3, 2, 1, 0];
        let parts = p.apply(&b, 4, &labels(4)).unwrap();
        assert_eq!(parts[0].settings.pages, [3, 2]);
        assert_eq!(parts[1].settings.pages, [1, 0]);
    }

    /// A custom paper the dialog keeps is found by name; an unknown one leaves the base's paper —
    /// the preset's own A4, which `over_base` laid over it before the rule could not name one.
    #[test]
    fn a_preset_names_standard_and_custom_papers() {
        let customs = [("Label 4×6".to_string(), (288.0, 432.0))];
        let p = preset(vec![rule(Some("1"), |r| r.paper = Some("Label 4×6".into()))]);
        let parts = p.apply_with_papers(&base(2), 2, &labels(2), &customs).unwrap();
        assert_eq!(parts[1].settings.paper, (288.0, 432.0));
        let p = preset(vec![rule(Some("1"), |r| r.paper = Some("Gone".into()))]);
        let parts = p.apply(&base(2), 2, &labels(2)).unwrap();
        assert_eq!(parts[1].settings.paper, PAPERS[4].1, "A4, the preset's own paper");
        // With no paper of its own the preset leaves the job's, which is the dialog's.
        let mut bare = preset(Vec::new());
        bare.paper = None;
        let parts = bare.apply(&base(2), 2, &labels(2)).unwrap();
        assert_eq!(parts[0].settings.paper, PAPERS[0].1, "the job's paper");
    }

    /// A saved preset reads back as it was written, rules included, and a value this build can't
    /// read skips that preset whole rather than printing half of it.
    #[test]
    fn presets_round_trip_through_json() {
        let mut p = preset(vec![
            rule(Some("2-3"), |r| {
                r.grayscale = Some(true);
                r.size = Some(SaveSize::Custom(80.0));
            }),
            rule(Some("4"), |r| {
                r.paper = Some("A3".into());
                r.orientation = Some(Orientation::Landscape);
                r.as_image = Some(true);
            }),
        ]);
        p.orientation = Some(Orientation::Portrait);
        p.size = Some(SaveSize::Shrink);
        p.layout = Some(SaveLayout::Poster { scale: 200.0, overlap: 18.0, cut_marks: true });
        p.duplex = Some(Some(Duplex::LongEdge));
        p.collate = Some(false);
        p.content = Some(Content::DocumentAndStamps);
        p.reverse = Some(true);
        let read = from_json(&to_json(&[p.clone()])).unwrap();
        assert_eq!(read, vec![p]);
        // A rule's size only applies to a Size layout; the saved Poster stays.
        let parts = read[0].apply(&base(4), 4, &labels(4)).unwrap();
        assert!(matches!(parts[1].settings.layout, Layout::Poster { .. }), "the saved layout is the base's");
        // A bad mode drops the preset; a repeated name keeps the first.
        let bad = serde_json::json!([{"name": "x", "size": {"mode": "nonsense"}}]);
        assert_eq!(from_json(&bad), Some(Vec::new()));
        // Two-sided reads back as it was written: "printer" is `Some(None)`, a name the printer
        // reads; an unknown one drops the preset.
        let read = from_json(&serde_json::json!([{"name": "x", "duplex": "printer"}])).unwrap();
        assert_eq!(read[0].duplex, Some(None), "left to the printer");
        let read = from_json(&serde_json::json!([{"name": "x", "duplex": "short-edge"}])).unwrap();
        assert_eq!(read[0].duplex, Some(Some(Duplex::ShortEdge)));
        let read = from_json(&serde_json::json!([{"name": "x", "duplex": "sideways"}])).unwrap();
        assert!(read.is_empty(), "an unknown two-sided choice drops the preset");
        let twice = serde_json::json!([{"name": "x"}, {"name": "x", "grayscale": true}]);
        let read = from_json(&twice).unwrap();
        assert_eq!(read.len(), 1);
        assert_eq!(read[0].grayscale, None, "the first one");
        // A saved layout keeps its own handling; a plain Size has none to save.
        let booklet = SaveLayout::from_layout(&Layout::Booklet { subset: BookletSubset::FrontOnly, binding: Binding::Right, creep: 2.0 });
        assert_eq!(
            booklet.map(|l| l.to_layout()),
            Some(Layout::Booklet { subset: BookletSubset::FrontOnly, binding: Binding::Right, creep: 2.0 })
        );
        assert_eq!(SaveLayout::from_layout(&Layout::Size(SizeMode::Fit)), None);
    }

    /// A saved layout wins over the saved Size mode: a preset of a poster prints a poster.
    #[test]
    fn a_preset_keeps_the_layout_it_was_saved_with() {
        let mut p = preset(Vec::new());
        p.size = Some(SaveSize::Fit);
        p.layout = Some(SaveLayout::Poster { scale: 150.0, overlap: 10.0, cut_marks: false });
        let parts = p.apply(&base(2), 2, &labels(2)).unwrap();
        assert!(matches!(parts[0].settings.layout, Layout::Poster { .. }), "the layout wins over the Size mode");
    }

    /// Black and white prints grey pictures when the job doesn't already print them: a driver
    /// with no grey setting then still prints grey.
    #[test]
    fn grey_turns_on_print_as_image_and_keeps_its_resolution() {
        let p = preset(vec![rule(Some("1"), |r| r.grayscale = Some(true))]);
        let parts = p.apply(&base(2), 2, &labels(2)).unwrap();
        let raster = parts[1].settings.raster.clone().expect("grey pictures");
        assert!(raster.grayscale);
        assert_eq!(raster.dpi, 300.0);
        let mut b = base(2);
        b.raster = Some(Raster { dpi: 150.0, grayscale: false, colour: None });
        let parts = p.apply(&b, 2, &labels(2)).unwrap();
        let raster = parts[1].settings.raster.clone().expect("pictures");
        assert!(raster.grayscale);
        assert_eq!(raster.dpi, 150.0, "the job's own resolution");
    }
}
