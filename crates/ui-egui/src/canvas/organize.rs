use super::{DocView, Edit, Pos2, Rect, ViewAction, pos2};
use craft::behavior::{GesturePhase, IconId, MiddleButton, Selection};
use craft::keymap::CommandRef;
use craft::pages::ui::thumbnails::{ORGANIZE_ZOOM, PageThumbnails, ThumbnailArrangement, ThumbnailEvent};
use craft::theme::Variant;
use craft::ui::bars::{Bar, BarKind};
use craft::ui::buttons::{Button, IconButton};
use craft::ui::contract::overlay::Anchor;
use craft::ui::contract::{Bind, DropMark, DropOperation, DropTarget, DropZone, ListDrag, Props as _, Show as _, ShowContainer as _};
use craft::ui::display::{Divider, Text};
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::runtime::drag;
use craft::ui::style::DataColor;
use craft::ui::tile_grid::ThumbnailSlider;

/// What `organize_grid` is shown with: the `Ui` it fills and the app's own settings it reads and writes.
// PLAN: assumed this struct is the `cx` of the call `organize_grid(view, doc, cx)` (pdf-canvas-w8); it carries `app.organize_zoom` and
// `app.invert_middle_drag` because `view` is borrowed out of `app.views`.
pub(super) struct GridCx<'a> {
    pub ui: &'a mut egui::Ui,
    pub session: &'a pdfcraft_engine::Session,
    pub zoom: &'a mut f64,
    pub invert_middle: bool,
}

/// The tile actions in the order `ThumbnailEvent::Action::action` indexes them.
const ROTATE_CCW: usize = 0;
const ROTATE_CW: usize = 1;
const DELETE: usize = 2;

/// A page drag that names the file it started in. `PageThumbnails` reports a reorder as keys, a
/// gap and a copy flag (`ReorderMove`), with nothing saying which document the pages belong to, so
/// a grid on another file's tab cannot tell a drag of its own rows from a drag of this file's, and
/// refuses both. This is what closes the gap: the grid that starts a drag publishes it, and the
/// tab strip reads it, so pages cross from one file to the other as they do in Acrobat — picked in
/// one file's grid, dragged onto the other file's tab, and taken by that file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OwnedPageDrag {
    /// The document the pages are read from.
    pub from: pdfcraft_engine::DocId,
    /// The pages, in display order, as the dragging grid shows them.
    pub pages: Vec<usize>,
    /// Whether the drag was a copy (the copy keys held).
    pub copy: bool,
}

/// The grid's id: the press owner `PageThumbnails::id` takes and `cancel_page_drags` ends. One place builds it, so the
/// two cannot drift; the pane key outlives `document_replaced`.
fn organize_grid_id(view: &DocView) -> egui::Id {
    egui::Id::unique(("organize-grid", view.view_key()))
}

/// The Pages panel grid's id, built the same way as [`organize_grid_id`].
pub(crate) fn pages_panel_grid_id(view: &DocView) -> egui::Id {
    egui::Id::unique(("pages-panel-grid", view.view_key()))
}

impl DocView {
    /// Open Organize Pages on the page being read (issue #1910). An empty selection means the
    /// current page, so a selection left from earlier that does not include it is dropped, and
    /// the grid scrolls its cell into view. Every way into the grid goes through here; closing
    /// it is a plain `organize = false`.
    pub fn open_organize(&mut self) {
        self.organize = true;
        let current = self.view.current;
        if !self.selected.items.is_empty() && !self.selected.contains(&current) {
            self.clear_page_selection(Some(current));
        }
        self.grid_reveal = Some(current);
    }

    /// Pages an organize command acts on: the selection, or the current page.
    pub fn target_pages(&self) -> Vec<usize> {
        if self.selected.items.is_empty() {
            vec![self.view.current]
        } else {
            let mut pages = self.selected.items.clone();
            pages.sort_unstable();
            pages
        }
    }

    pub fn select_pages(&mut self, pages: &[usize]) {
        let mut items: Vec<usize> = pages.iter().copied().filter(|p| *p < self.page_count).collect();
        items.sort_unstable();
        items.dedup();
        let first = items.first().copied();
        self.selected = Selection::new(items, first, first);
        if let Some(first) = first {
            self.view.current = first;
        }
    }

    /// Drop the page selection; a later ⇧-click ranges from `anchor`.
    pub fn clear_page_selection(&mut self, anchor: Option<usize>) {
        self.selected = Selection::new(Vec::new(), None, anchor.filter(|a| *a < self.page_count));
    }

    /// Ends a page drag the Organize grid or the Pages panel holds open: its indices came from a document the edit,
    /// undo, redo or replacement has since changed.
    pub(crate) fn cancel_page_drags(&self, ctx: &egui::Context) {
        PageThumbnails::cancel_press(ctx, organize_grid_id(self));
        PageThumbnails::cancel_press(ctx, pages_panel_grid_id(self));
    }
}

/// The gap in the full page order that a move of `pages` (sorted) to `to` (counted without them) drops at.
fn gap_of(pages: &[usize], to: usize) -> usize {
    let mut gap = to;
    for p in pages {
        if *p < gap {
            gap += 1;
        } else {
            break;
        }
    }
    gap
}

/// A move (or, with `copy`, a duplication) of pages inside the view's own document, from an
/// Organizer action: one edit, and the tab's record of the pages other files took follows.
pub(crate) fn organize_move_within(view: &mut DocView, pages: &[usize], at: usize, copy: bool) {
    let mut pages = pages.to_vec();
    pages.sort_unstable();
    pages.dedup();
    let Some(first) = pages.first().copied() else { return };
    // A move asked for "at the end" (the grid's own gaps are always real indices) still lands on
    // a page of this document.
    let at = at.min(view.page_count);
    if copy {
        let gap = gap_of(&pages, at);
        view.session.pending_edit = Some(Edit::DuplicatePages { pages, at: Some(gap) });
        return;
    }
    if at == first {
        return;
    }
    view.session.pending_edit = Some(Edit::MovePages { pages, to: at });
}

/// A committed drag: a move, or with the copy modifier a duplicate at the gap.
fn commit_reorder(view: &mut DocView, mut pages: Vec<usize>, to: usize, copy: bool) {
    pages.sort_unstable();
    pages.dedup();
    let Some(first) = pages.first().copied() else { return };
    let count = pages.len();
    if copy {
        // The copies land at the gap as it is: nothing leaves its place.
        let gap = gap_of(&pages, to);
        view.session.pending_edit = Some(Edit::DuplicatePages { pages, at: Some(gap) });
        view.selected = Selection::new((gap..gap + count).collect(), Some(gap), Some(gap));
        return;
    }
    let contiguous = pages.windows(2).all(|w| w[1] == w[0] + 1);
    // A contiguous run dropped where it is moves nothing.
    if contiguous && to == first {
        return;
    }
    view.session.pending_edit = Some(Edit::MovePages { pages, to });
    view.selected = Selection::new((to..to + count).collect(), Some(to), Some(to));
}

/// The page menu's rows: Extract, Split, Replace, a rule, Cut, Copy, Paste after.
fn page_menu(ui: &mut egui::Ui, view: &mut DocView, editable: bool) {
    if MenuItem::new(tl!("Extract pages")).show(ui).ran {
        view.pending_action = Some(ViewAction::Extract);
    }
    if MenuItem::new(tl!("Split document…")).show(ui).ran {
        view.pending_action = Some(ViewAction::SplitBeforeSelected);
    }
    if MenuItem::new(tl!("Replace pages…")).enabled(editable).show(ui).ran {
        view.pending_action = Some(ViewAction::ReplacePages);
    }
    Divider::horizontal().show(ui);
    if MenuItem::new(tl!("Cut")).enabled(editable).show(ui).ran {
        view.pending_action = Some(ViewAction::CopyPages { cut: true });
    }
    if MenuItem::new(tl!("Copy")).show(ui).ran {
        view.pending_action = Some(ViewAction::CopyPages { cut: false });
    }
    if MenuItem::new(tl!("Paste after")).enabled(editable).show(ui).ran {
        view.pending_action = Some(ViewAction::PastePages);
    }
}

/// This grid as the place a page drag from another file lands, and where in it: the page the release
/// joins the file before, and the bar that says so.
///
/// The grid has to say it itself. It takes an `OsFiles` drop and its own reorder, and a page drag
/// reports keys and a gap with nothing naming the file it came from, so no target the grid declared
/// matched the payload: craft found nothing under the pointer that would take it, which is the
/// forbidden cursor the app showed, and the release did nothing at all. This target is what makes
/// the cursor one that takes the pages — and its mark, the bar over the grid where they will land.
struct TakesPageDrag {
    /// The grid the drag started in: its own pages are that grid's reorder, not a drop here.
    from: egui::Id,
    /// The cards [`page_cards`] lays out for this file, in the grid's coordinates.
    cards: Vec<Rect>,
    /// The grid's rect on screen, which the cards are read against.
    rect: Rect,
    /// The file's tab over the grid: a release there takes the pages at the end of the file, so the
    /// tab answers too, and the cursor over it is the same one that takes them.
    tab: Option<Rect>,
}

impl DropTarget<ListDrag<usize>> for TakesPageDrag {
    type Drop = (usize, DropMark);

    fn accept(&self, drag: &ListDrag<usize>, at: Pos2, _: DropOperation) -> Option<(usize, DropMark)> {
        if drag.list == self.from || drag.keys.is_empty() {
            return None;
        }
        // Over the file's tab the pages join the file's end, and the tab itself marks it.
        if let Some(tab) = self.tab.filter(|tab| tab.contains(at)) {
            return Some((usize::MAX, DropMark::Into(tab)));
        }
        if !self.rect.contains(at) {
            return None;
        }
        let place = place_of(&self.cards, at - self.rect.min.to_vec2());
        let (from, to) = bar_of(&self.cards, place)?;
        Some((place, DropMark::line(from, to)))
    }

    fn mark(&self, drop: &(usize, DropMark)) -> DropMark {
        drop.1
    }
}

/// The grid for another tab's file: its pages, read here, and the place a page dragged out of the
/// first tab's grid lands — [`TakesPageDrag`] is what takes it, where the bar says.
///
/// The button below the grid does the same move in words, for the pages picked in the first tab, so
/// the move is reachable without a drag as well as by one.
fn other_tab_grid(view: &mut DocView, doc: &pdfcraft_engine::Document, tab: Option<Rect>, cx: &mut GridCx<'_>) {
    let count = doc.info.pages.len();
    // The tab shows the file whole: a page that left it was deleted from it, so the document is
    // the only record of which pages there are.
    let pages = super::pictures::TabPages::new(cx.session, doc.id);
    let picked = view.target_pages();
    // Taking pages out of this file is a change to it: one that may not be assembled is only
    // copied, and the file the pages came from is kept whole.
    let source_editable = cx.session.get(view.id).is_some_and(|d| d.allows_assembly());
    let name = doc.name.clone();
    let label = match picked.len() {
        0 => tl!("Pick pages in the first tab to move them here").to_string(),
        1 => crate::i18n::fmt(tl!("Move page {p} into {name}"), &[("p", &(picked[0] + 1).to_string()), ("name", &name)]),
        k => crate::i18n::fmt(tl!("Move {n} pages into {name}"), &[("n", &k.to_string()), ("name", &name)]),
    };
    let hint = craft::ui::contract::TooltipSpec::new(tl!("Take the pages picked in the first tab out of that file and add them at the end of this one"));
    if Button::new(label).variant(Variant::SECONDARY).enabled(!picked.is_empty()).tooltip(hint).show(cx.ui).clicked() {
        view.pending_action = Some(crate::canvas::ViewAction::OrganizeMove {
            from: view.id,
            to: doc.id,
            pages: picked,
            at: usize::MAX,
            copy: !source_editable,
        });
        return;
    }
    Text::new(tl!("Or drag a page out of the first tab's grid and let it go here, where it should go.")).show(cx.ui);
    let mut picked_here = Selection::new(Vec::new(), None, None);
    let out = PageThumbnails::new(tl!("Pages"), &pages, &mut picked_here, 0, DataColor::new(egui::Color32::WHITE))
        .id(organize_grid_id(view).with(doc.id))
        .arrangement(ThumbnailArrangement::Organize)
        // Read-only: nothing here edits that file, and only the pages asked for are taken over.
        .editable(false)
        .size(&mut *cx.zoom)
        .middle_button(MiddleButton::Pan)
        .show(cx.ui);
    view.middle_scrolling = out.auto_scrolling;
    // This grid takes a page drag held from another file: the target says so, so the cursor stops
    // refusing it and the bar marks where the pages land. It registers on every pass such a drag is
    // held, and the drop it returns is the release. The cards are laid out only for a drag, so a
    // grid nobody drags to costs nothing.
    let grid_id = organize_grid_id(view).with(doc.id);
    let dropped = match dragged_pages(cx.ui.ctx(), organize_grid_id(view)).filter(|drag| drag.from != doc.id) {
        Some(_) => {
            // The zone holds the grid and the file's tab over it, since a release on either takes
            // the pages and the zone is where craft reads the pointer before asking the target.
            let zone = DropZone::new(cx.ui.layer_id(), tab.map_or(out.response.rect, |tab| out.response.rect.union(tab)));
            let cards = page_cards(cx.ui, out.response.rect, count, *cx.zoom);
            let target = TakesPageDrag { from: grid_id, cards, rect: out.response.rect, tab };
            drag::zone_target(cx.ui, grid_id.with("pages"), zone, &target)
        }
        None => None,
    };

    // The release: Acrobat's drag from one file's page to the other's, with the pages landing at the
    // place the bar marked. The tab strip is drawn before this grid, so a release over a tab has
    // already taken the pages and cleared the drag here: this answers only for a release it left.
    if let Some((at, _)) = dropped
        && let Some(drag) = dragged_pages(cx.ui.ctx(), organize_grid_id(view))
    {
        drop_pages_on_tab(view, drag, view.organize_files.active(), at);
        clear_drag(cx.ui.ctx());
        return;
    }

    for event in out.events {
        // One page, or the run picked here, joins this view's document at the end; a double-click
        // is the whole gesture, so an accidental drag never moves pages between files.
        if let ThumbnailEvent::Activate(page) = event
            && page < count
        {
            let mut pages = picked_here.items.iter().copied().filter(|k| *k < count).collect::<Vec<_>>();
            if !pages.contains(&page) {
                pages.push(page);
            }
            pages.sort_unstable();
            pages.dedup();
            view.pending_action = Some(crate::canvas::ViewAction::OrganizeMove {
                from: doc.id,
                to: view.id,
                pages,
                at: usize::MAX,
                copy: !doc.allows_assembly(),
            });
        }
    }
}

/// What a click on Organize's tab strip asked for.
enum TabPick {
    /// Bring tab `at` to the front.
    Show(usize),
    /// Add a file as a tab.
    Add,
    /// Close tab `at`.
    Close(usize),
    /// Pages dragged from a grid were released over tab `at`: they join that file, at its end.
    DropOn(usize),
}

/// The file tabs over the grid, and what was clicked: a tab, its ×, or the + at the end. This
/// document is the first tab and its × closes Organize, as the grid's own Close does.
fn organize_tabs(
    ui: &mut egui::Ui,
    view: &mut DocView,
    session: &pdfcraft_engine::Session,
    own_name: &str,
    grid_list: Option<egui::Id>,
    // The shown tab's rect, for the grid to take a release over it: the tab hands the pages to the
    // file's end, and the cursor over it must be the one that takes them.
    shown_tab: &mut Option<Rect>,
) -> Option<TabPick> {
    // The strip follows the session's documents, this view's first; it is synced here so a file
    // opened or closed as a tab joins or leaves it without the Organize code watching for it.
    let open: Vec<(pdfcraft_engine::DocId, String, usize)> =
        session.docs().iter().map(|d| (d.id, d.name.clone(), d.info.pages.len())).collect();
    let (active, names): (usize, Vec<String>) = {
        let mut files = std::mem::take(&mut view.organize_files);
        files.sync(view.id, own_name, &open);
        let names = files.files().iter().map(|f| f.name.clone()).collect();
        let active = files.active();
        view.organize_files = files;
        (active, names)
    };
    let mut picked = None;
    Bar::new(tl!("Open files"), BarKind::Tool).show(ui, |ui, _| {
        // The bar redraws from this closure, so each tab's name is given to `Button` as its own
        // owned label rather than taken out of the list.
        for (at, name) in names.iter().enumerate() {
            // The file's name, and its own × beside it: two buttons, so the tab reads as a tab
            // and the × is a target of its own.
            let label = Button::new(name.clone()).variant(if at == active { Variant::PRIMARY } else { Variant::GHOST });
            let shown = label.show(ui);
            if at == active {
                *shown_tab = Some(shown.response.rect);
            }
            if shown.clicked() {
                picked = Some(TabPick::Show(at));
            }
            // A page drag released over a tab hands those pages to that file, which is Acrobat's
            // drag from page to page: pick them in one grid, drag them onto the other file's tab.
            // The tab's own rect is asked rather than its hover, because the press the drag holds
            // belongs to the grid, which keeps this bar from being the hovered control.
            let over = ui.ctx().input(|i| i.pointer.latest_pos()).is_some_and(|p| shown.response.rect.contains(p));
            if over && ui.ctx().input(|i| i.pointer.any_released()) && grid_list.is_some_and(|list| dragged_pages(ui.ctx(), list).is_some()) {
                picked = Some(TabPick::DropOn(at));
            }
            // Held over a tab without letting go, the pointer asks for that file: it comes forward,
            // and the page is then let go in its grid. That is the step Acrobat's drag takes, and it
            // is the only way to reach a grid that is not on screen while another one is dragged
            // from. Only a held drag does this, so a plain press on a tab stays a press, and the
            // release over the tab takes the pages at the end of that file.
            let held = grid_list.is_some_and(|list| dragged_pages(ui.ctx(), list).is_some());
            if over && held && at != active && ui.ctx().input(|i| i.pointer.any_down()) && spring_loaded(ui.ctx(), at) {
                picked = Some(TabPick::Show(at));
            }
            let close = IconButton::new(IconId::new("close"))
                .label(if at == 0 { tl!("Close Organize pages") } else { tl!("Close this file's tab") })
                .show(ui)
                .clicked();
            if close {
                picked = Some(TabPick::Close(at));
            }
        }
        if IconButton::new(IconId::new("plus")).label(tl!("Add a file to Organize")).show(ui).clicked() {
            picked = Some(TabPick::Add);
        }
    });
    picked
}

/// Where a running page drag is held, in egui's own memory: the grid that started it stores it
/// each pass of the drag and forgets it when the button comes up, and the tab strip reads it as the
/// pointer lets go over a tab. Keyed by nothing else, since only one drag runs at a time.
const DRAG_KEY: &str = "organize-page-drag";

/// Publish the pages `drag` carries as the drag in progress, which the tab strip reads.
pub(crate) fn hold_drag(ctx: &egui::Context, drag: OwnedPageDrag) {
    ctx.memory_mut(|m| m.data.insert_temp(egui::Id::new(DRAG_KEY), drag));
}

/// The pages the drag in progress carries, if any.
///
/// craft's own drag session names the rows and the collection they were grabbed in, and it runs
/// from the grab to the release wherever the pointer goes, so a tab bar, drawn before the grid that
/// started it, reads the drag it is about to receive. The note in egui's memory says which file
/// those rows are pages of: the grid publishes it while the drag runs.
pub(crate) fn dragged_pages(ctx: &egui::Context, list: egui::Id) -> Option<OwnedPageDrag> {
    let rows = drag::active::<ListDrag<usize>>(ctx).filter(|rows| rows.list == list)?;
    ctx.memory(|m| m.data.get_temp::<OwnedPageDrag>(egui::Id::new(DRAG_KEY)))
        .filter(|held| held.pages == rows.keys)
}

/// Forget the drag: its pages landed, or the button came up away from a tab.
pub(crate) fn clear_drag(ctx: &egui::Context) {
    ctx.memory_mut(|m| m.data.remove::<OwnedPageDrag>(egui::Id::new(DRAG_KEY)));
    ctx.memory_mut(|m| m.data.remove::<(usize, f64)>(egui::Id::new(HOVER_KEY)));
}

/// Which tab a dragged page was last held over, and since when. Acrobat's drag from page to page
/// works on a tab in two steps: hold the page over the other file's tab, that file comes forward,
/// and the page is then let go where it belongs in its grid. This is the first step's state.
const HOVER_KEY: &str = "organize-drag-hover-tab";

/// How long a dragged page rests on a tab before that tab's file comes forward, in seconds. Acrobat's
/// dwell is about this long, long enough not to drive by a tab on the way somewhere else.
const SPRING_LOAD: f64 = 0.45;

/// The tab the drag has rested on for long enough, if it has: the file to bring forward while pages
/// are still held. `at` is the tab's position in the strip.
fn spring_loaded(ctx: &egui::Context, at: usize) -> bool {
    let now = ctx.input(|i| i.time);
    let since = ctx.memory(|m| m.data.get_temp::<(usize, f64)>(egui::Id::new(HOVER_KEY)));
    let since = match since {
        Some((held, since)) if held == at => since,
        _ => {
            ctx.memory_mut(|m| m.data.insert_temp(egui::Id::new(HOVER_KEY), (at, now)));
            return false;
        }
    };
    now - since >= SPRING_LOAD
}

/// The cards the Organize grid of `count` pages lays out in the `grid` rect at `zoom`, in the grid's
/// own coordinates.
///
/// The grid draws equal cards: every page gets one at the card thumbnail times the zoom, with a
/// caption under it and, in Organize, the action band, and they wrap into the columns the width
/// takes. `craft::ui::tile_grid::arrange` makes that arrangement from the same settings the grid gives
/// it, so the cards here are the ones it draws — one source for both the place a release takes and
/// the bar that marks it.
fn page_cards(ui: &egui::Ui, grid: Rect, count: usize, zoom: f64) -> Vec<Rect> {
    let env = craft::ui::runtime::env::Env::of(ui);
    let tokens = &env.tokens;
    let control = craft::ui::style::StyleCx::of_env(ui.ctx(), &env).control();
    // `Sizes::of` and `Sizes::around` for a card tile captioned below, without a detail line: the
    // padding, then the caption's gap and the name's line under the picture, and with
    // `TileActionPlace::Band` the action band's height above and below it and its column beside it.
    let pad = tokens.space.pad.control;
    let line = tokens.typography.get(craft::theme::TypeRole::BodyStrong).line_height;
    let band = control.height;
    let around = craft::ui::tile_grid::Around::new(band + control.icon, band + control.icon, band, band + pad + line + pad);
    let side = tokens.size.thumb.card * zoom as f32;
    // `GridSizes::of` and `spacing`: a card grid's gap is the section one, and a captioned tile keeps
    // the inline gap at the content's edge.
    let spacing = craft::ui::tile_grid::ArrangeSpacing::new(tokens.space.gap.section, tokens.space.gap.inline, 0.0);
    // Every page is fitted into one portrait card, as `grid_aspect` has Organize lay them out. The
    // pages of a viewed file are the whole file, with no sections, so no group names any of them.
    let aspects = vec![0.85; count];
    let groups: [craft::ui::tile_grid::TileGroup<usize>; 0] = [];
    let arrangement = craft::ui::tile_grid::arrange(&aspects, &groups, grid.width(), craft::ui::tile_grid::Tiling::cards(side, 0.85), spacing, around);
    arrangement
        .tiles
        .iter()
        .map(|tile| {
            Rect::from_min_max(
                pos2(tile.left() - around.start, tile.top() - around.top),
                pos2(tile.right() + around.end, tile.bottom() + around.bottom),
            )
        })
        .collect()
}

/// Where the pages go among `cards`, the pointer being at `at` in the grid's coordinates: before the
/// page it is on when it is on that page's first half, after it on the second, and past the last
/// page after the end of the file.
fn place_of(cards: &[Rect], at: Pos2) -> usize {
    if let Some(page) = cards.iter().position(|card| card.contains(at)) {
        // The half of the card the pointer is on, as the grid marks the gap for its own drops.
        return page + usize::from(at.x > cards[page].center().x);
    }
    // Beside the cards and below them: the first card of the pointer's row that starts past it, and
    // after every row the end of the file.
    cards.iter().position(|card| card.top() <= at.y && at.y <= card.bottom() && card.left() > at.x).unwrap_or(cards.len())
}

/// The bar a drop at `place` draws: the line between the cards the pages land between, down the
/// height of the card it borders and clear of the rows above and below. `None` for a grid with no
/// card to stand beside.
fn bar_of(cards: &[Rect], place: usize) -> Option<(Pos2, Pos2)> {
    let band = cards.get(place).or(cards.last())?;
    // On the near edge of the page the pages go before; after the last page, on the far edge of its
    // card, which is where the next page would start.
    let x = cards.get(place).map_or(band.right(), |card| card.left());
    let clear = band.height() * 0.04;
    Some((pos2(x, band.top() + clear), pos2(x, band.bottom() - clear)))
}

/// Bring tab `at` to the front. The bar's actions and the page commands stay this document's, so
/// its selection and page are kept as they are; another file's grid is read-only, and that is
/// the pick it is made with.
fn resolve_tab(view: &mut DocView, at: usize) {
    view.organize_files.activate(at);
}

/// Pages dragged from one file's grid and released over tab `tab`: they join that file at `at`, or
/// at its end when `at` is [`usize::MAX`]. A release on the tab itself is read there, without the
/// file's grid on screen to say where among its pages the pointer is, so it takes them at the end;
/// holding the page over the tab instead brings that file forward, and the release then lands in its
/// grid at the place the bar marks (`place_of`). That two-step is Acrobat's drag from one file's
/// page to the other's.
fn drop_pages_on_tab(view: &mut DocView, drag: OwnedPageDrag, tab: usize, at: usize) {
    let Some(to) = view.organize_files.files().get(tab).map(|f| f.doc) else { return };
    if to == drag.from || drag.pages.is_empty() {
        return;
    }
    view.pending_action = Some(crate::canvas::ViewAction::OrganizeMove {
        from: drag.from,
        to,
        pages: drag.pages,
        at,
        // Handing a page to another file takes it out of this one, unless this one may not be
        // assembled: then it is copied, and the file it came from keeps it.
        copy: drag.copy,
    });
}

/// Organize pages: the file tabs, the page operations bar and a thumbnail grid (Acrobat's Organize
/// Pages view). Click picks, ⌘-click toggles, ⇧-click extends; double-click opens the page.
///
/// The first tab is this view's own document and the bar's actions act on it, as they always have.
/// Other tabs are documents opened inside Organize, read side by side: their grid takes a drag of
/// pages into it as a move from this document ([`ViewAction::OrganizeMove`]), and pages can be
/// dragged from it back onto this one.
pub(super) fn organize_grid(view: &mut DocView, doc: &pdfcraft_engine::Document, cx: &mut GridCx<'_>) {
    let info = &doc.info;
    let editable = doc.allows_assembly();
    let dirty = doc.dirty;
    let n = info.pages.len();
    let targets = view.target_pages();
    let (first, last) = (targets.first().copied().unwrap_or(0), targets.last().copied().unwrap_or(0));
    let label = match view.selected.items.len() {
        0 => crate::i18n::fmt(tl!("Page {p} of {n}"), &[("p", &(view.view.current + 1).to_string()), ("n", &n.to_string())]),
        1 => tl!("1 page selected").to_string(),
        k => crate::i18n::fmt(tl!("{n} pages selected"), &[("n", &k.to_string())]),
    };
    let (mut earlier, mut later, mut save, mut close) = (false, false, false, false);
    let zoom = &mut *cx.zoom;
    Bar::new(tl!("Organize pages"), BarKind::Tool)
        .trailing(|ui, _| {
            ThumbnailSlider::new(tl!("Page size"), Bind::bound(&mut *zoom), ORGANIZE_ZOOM).show(ui);
            // What the grid shows is what is saved.
            // PLAN: assumed `Props::tooltip(impl Into<Tooltip>)` and `TooltipSpec -> Tooltip`.
            let hint = craft::ui::contract::TooltipSpec::new(tl!("Save these pages as one PDF")).disabled_text(tl!("No changes to save"));
            save |= Button::new(tl!("Save pages")).variant(Variant::PRIMARY).enabled(dirty).tooltip(hint).show(ui).clicked();
            close |= Button::new(tl!("Close")).variant(Variant::GHOST).icon(IconId::new("close")).show(ui).clicked();
        })
        .show(cx.ui, |ui, _| {
            Text::new(label.clone()).show(ui);
            earlier = IconButton::new(IconId::new("chevron_left")).label(tl!("Move earlier")).enabled(editable && first > 0).show(ui).clicked();
            later = IconButton::new(IconId::new("chevron_right")).label(tl!("Move later")).enabled(editable && last + 1 < n).show(ui).clicked();
        });
    if earlier {
        view.session.pending_edit = Some(Edit::MovePages { pages: targets.clone(), to: first - 1 });
    }
    if later {
        view.session.pending_edit = Some(Edit::MovePages { pages: targets, to: first + 1 });
    }
    if save {
        view.pending_action = Some(ViewAction::Save);
    }
    if close {
        view.organize = false;
    }

    // The file tabs: this document first, then whatever was opened inside Organize. A click brings
    // a tab forward; the + adds a file; a tab's × closes it (this document's × closes Organize).
    let own_name = doc.name.clone();
    let mut close_tab = None;
    // Read before the strip: the strip answers with the move when a drop lands, and the pages have
    // to be taken from the drag it read. A page drag names the grid it started in, and the note in
    // memory names the file those rows are pages of. The drag session outlives the release by a
    // pass, so the strip, drawn first, still finds the drag on the pass the pointer comes up.
    let grid_list = drag::active::<ListDrag<usize>>(cx.ui.ctx()).map(|drag| drag.list);
    let dragged = grid_list.and_then(|list| dragged_pages(cx.ui.ctx(), list));
    let mut shown_tab = None;
    if let Some(picked) = organize_tabs(cx.ui, view, cx.session, &own_name, grid_list, &mut shown_tab) {
        match picked {
            TabPick::Show(at) => {
                resolve_tab(view, at);
                return;
            }
            TabPick::Add => view.pending_action = Some(ViewAction::OrganizeAddFiles),
            TabPick::DropOn(at) => {
                if let Some(drag) = dragged {
                    drop_pages_on_tab(view, drag, at, usize::MAX);
                    // This document took them, since its grid is the only one shown: the pages are
                    // its to show now, so the grid comes back to the first tab.
                    view.organize_files.activate(0);
                } else {
                    // The file that took them comes forward, so the pages are seen where they
                    // landed, as Acrobat shows the document a drag was dropped on.
                    resolve_tab(view, at);
                }
                return;
            }
            TabPick::Close(at) => {
                if at == 0 {
                    view.organize = false;
                } else if let Some(doc) = view.organize_files.files().get(at).map(|f| f.doc) {
                    close_tab = Some(doc);
                }
            }
        }
    }
    if let Some(doc) = close_tab {
        view.pending_action = Some(ViewAction::OrganizeClose(doc));
    }

    // Another tab's file gets its own grid: this document keeps its selection, page and bar, and
    // only the grid's contents change. It comes after the bar above, so a click that adds or
    // closes a file is not also read as an action on a page.
    if view.organize_files.showing_other()
        && let Some(other) = view.organize_files.shown()
        && let Some(d) = cx.session.get(other)
    {
        other_tab_grid(view, d, shown_tab, cx);
        return;
    }

    let pages = super::pictures::DocPages::new(cx.session, view.id);
    let actions = [
        (IconId::new("rotate_ccw"), CommandRef::new("page.rotate_ccw")),
        (IconId::new("rotate_cw"), CommandRef::new("page.rotate")),
        (IconId::new("trash-2"), CommandRef::new("page.delete")),
    ];
    // Each action names the page it acts on, so a screen reader can tell one tile's buttons from the next.
    let action_label = |action: usize, page: usize| {
        let template = match action {
            ROTATE_CCW => tl!("Rotate page {label} counterclockwise"),
            ROTATE_CW => tl!("Rotate page {label} clockwise"),
            _ => tl!("Delete page {label}"),
        };
        let label = info.pages.get(page).map_or_else(|| (page + 1).to_string(), |p| p.label.clone());
        crate::i18n::fmt(template, &[("label", &label)]).into()
    };
    let insert_label = |at: usize| {
        match info.pages.get(at) {
            Some(p) => crate::i18n::fmt(tl!("Insert a file before page {label}"), &[("label", &p.label)]),
            None => tl!("Insert a file at the end").to_string(),
        }
        .into()
    };
    let middle = if cfg!(target_os = "linux") { MiddleButton::AutoScroll } else { MiddleButton::Pan };
    let current = view.view.current;
    let reveal = view.grid_reveal;
    if reveal.is_some() {
        cx.ui.ctx().data_mut(|data| data.insert_temp(organize_grid_id(view).with("reveal-drawn"), true));
    }
    let id = organize_grid_id(view);
    // PLAN: assumed `PageThumbnails::invert_middle(bool)` beside `middle_button` (pdf-canvas-w6).
    // With nothing picked, the current page shows as the picked one, as in production; that is a display, so the view's
    // own selection stays empty until a click changes it.
    let seeded = view.selected.items.is_empty() && current < n;
    let mut shown = if seeded { Selection::new(vec![current], Some(current), Some(current)) } else { view.selected.clone() };
    let out = PageThumbnails::new(tl!("Pages"), &pages, &mut shown, current, DataColor::new(egui::Color32::WHITE))
        .id(id)
        .arrangement(ThumbnailArrangement::Organize)
        .editable(editable)
        .size(&mut *cx.zoom)
        .actions(&actions)
        .action_label(&action_label)
        .insert_label(&insert_label)
        .middle_button(middle)
        .invert_middle(cx.invert_middle)
        .reveal(reveal)
        .show(cx.ui);
    if !seeded || shown.items != [current] {
        view.selected = shown;
    }
    view.middle_scrolling = out.auto_scrolling;

    // The menu is open from the request until a row runs or it is dismissed.
    // PLAN: assumed the open anchor needs a remembered slot; egui's temp data keyed by the grid stands in for it.
    let menu_id = id.with("menu");
    let mut opened = None;
    for event in out.events {
        match event {
            ThumbnailEvent::Go(page) => view.go_to_page(page),
            // A drag ends as a commit, a keyboard move as a set; proposals during the drag move nothing.
            ThumbnailEvent::Reorder(edit) if matches!(edit.phase(), Some(GesturePhase::Commit) | None) => {
                if let Some(mv) = edit.value() {
                    commit_reorder(view, mv.keys.clone(), mv.to, mv.copy);
                }
            }
            ThumbnailEvent::Delete(pages) => view.session.pending_edit = Some(Edit::DeletePages { pages }),
            ThumbnailEvent::Activate(page) => {
                view.organize = false;
                view.go_to_page(page);
            }
            ThumbnailEvent::ContextMenu(request) => opened = Some(request.at),
            ThumbnailEvent::Insert(at) => view.pending_action = Some(ViewAction::InsertFromFileAt(at)),
            ThumbnailEvent::FilesDropped { insert, files, .. } => {
                view.grid_gap = Some(insert);
                view.dropped_files = Some((insert, files));
            }
            ThumbnailEvent::Action { page, action, .. } => {
                view.session.pending_edit = match action {
                    ROTATE_CCW => Some(Edit::RotatePages { pages: vec![page], degrees: -90 }),
                    ROTATE_CW => Some(Edit::RotatePages { pages: vec![page], degrees: 90 }),
                    DELETE => Some(Edit::DeletePages { pages: vec![page] }),
                    _ => view.session.pending_edit.take(),
                };
            }
            _ => {}
        }
    }
    if opened.is_some() {
        cx.ui.data_mut(|d| d.insert_temp(menu_id, opened));
    }
    if let Some(at) = cx.ui.data(|d| d.get_temp::<Option<Pos2>>(menu_id)).flatten() {
        let mut open = true;
        Menu::context(tl!("Page"), &out.response)
            .anchor(Anchor::Point(at))
            .open(Bind::bound(&mut open))
            .show(cx.ui, |ui, _| page_menu(ui, view, editable));
        if !open {
            cx.ui.data_mut(|d| d.insert_temp::<Option<Pos2>>(menu_id, None));
        }
    }

    // Publish what the running drag carries, so the tab strip can take a release over another
    // file's tab as a move into that file. The rows are craft's drag session, live from the grab to
    // the release; the copy flag is the move the release would make here, and while the pointer is
    // over this grid that is the flag. Held, it is what the tab strip reads next pass. Let go, the
    // session ends and the note goes with it.
    let held = cx.ui.ctx().input(|i| i.pointer.any_down());
    if let Some(rows) = drag::active::<ListDrag<usize>>(cx.ui.ctx()).filter(|rows| held && rows.list == id) {
        let copy = out.drop_target.as_ref().is_some_and(|mv| mv.copy);
        hold_drag(cx.ui.ctx(), OwnedPageDrag { from: view.id, pages: rows.keys.clone(), copy });
    } else {
        clear_drag(cx.ui.ctx());
    }
}


/// Retire a reveal only after the pass that drew it is known to have survived.
pub(crate) fn finish_reveal(view: &mut DocView, ctx: &egui::Context) {
    let id = organize_grid_id(view).with("reveal-drawn");
    let drawn = ctx.data_mut(|data| data.remove_temp::<bool>(id)).unwrap_or(false);
    if drawn && !ctx.will_discard() {
        view.grid_reveal = None;
    }
}
