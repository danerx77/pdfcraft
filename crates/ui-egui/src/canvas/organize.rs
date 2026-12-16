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

/// The outline a tab shows while it holds a page drag: the blue a page's cursor takes over a drop.
const TAKING_BLUE: egui::Color32 = egui::Color32::from_rgb(0x14, 0x73, 0xE6);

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
        for file in self.organize_files.files() {
            PageThumbnails::cancel_press(ctx, organize_grid_id(self).with(file.doc));
        }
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

/// The edit a committed drag makes in the file its grid shows: `pages` to `to` (counted without
/// them), or with `copy` duplicates at that gap. `None` when nothing would move. Also answers where
/// the pages are afterwards.
pub(crate) fn reorder_edit(mut pages: Vec<usize>, to: usize, copy: bool) -> Option<(Edit, std::ops::Range<usize>)> {
    pages.sort_unstable();
    pages.dedup();
    let first = pages.first().copied()?;
    let count = pages.len();
    if copy {
        // The copies land at the gap as it is: nothing leaves its place.
        let gap = gap_of(&pages, to);
        return Some((Edit::DuplicatePages { pages, at: Some(gap) }, gap..gap + count));
    }
    let contiguous = pages.windows(2).all(|w| w[1] == w[0] + 1);
    // A contiguous run dropped where it is moves nothing.
    if contiguous && to == first {
        return None;
    }
    Some((Edit::MovePages { pages, to }, to..to + count))
}

/// A committed drag in the view's own grid.
fn commit_reorder(view: &mut DocView, pages: Vec<usize>, to: usize, copy: bool) {
    let Some((edit, landed)) = reorder_edit(pages, to, copy) else { return };
    let first = landed.start;
    view.session.pending_edit = Some(edit);
    view.selected = Selection::new(landed.collect(), Some(first), Some(first));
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

/// A file's tab as the place a page drag lands: over it the pointer takes the pages instead of
/// refusing them — craft asks the targets registered over the pointer, and a tab that registered
/// none is what showed the forbidden cursor — and letting go hands them to that file, at its end.
struct TabDrop {
    /// The tab's position in the strip, which is the tab the pages join.
    at: usize,
    /// The tab's rect on screen, which the mark paints as the place the pages go.
    rect: Rect,
}

impl DropTarget<ListDrag<usize>> for TabDrop {
    type Drop = usize;

    fn accept(&self, drag: &ListDrag<usize>, _: Pos2, _: DropOperation) -> Option<usize> {
        (!drag.keys.is_empty()).then_some(self.at)
    }

    fn mark(&self, _: &usize) -> DropMark {
        DropMark::Into(self.rect)
    }
}

/// The window's own document tabs as places an Organize page drag lands: the pages join the end of
/// the file whose tab they are let go on, as over that file's tab above the grid. Without a target
/// there the pointer showed the forbidden cursor.
pub(crate) fn take_page_drag_on_window_tabs(app: &mut crate::PdfCraftApp, ui: &egui::Ui, tabs: &[(pdfcraft_engine::DocId, Rect)]) {
    let Some(drag) = held_page_drag(ui.ctx()) else { return };
    let owners = egui::Id::unique("organize-window-tab-drop");
    for (at, &(to, rect)) in tabs.iter().enumerate() {
        if to == drag.from {
            continue;
        }
        let zone = DropZone::new(ui.layer_id(), rect);
        if drag::zone_target(ui, owners.with(at), zone, &TabDrop { at, rect }).is_none() {
            continue;
        }
        if let Some(view) = app.active.and_then(|i| app.views.get_mut(i)) {
            view.pending_action = Some(ViewAction::OrganizeMove { from: drag.from, to, pages: drag.pages.clone(), at: usize::MAX, copy: drag.copy });
        }
        clear_drag(ui.ctx());
        clear_pending_drop(ui.ctx());
        return;
    }
}

/// A page drag from another file released on the grid of `doc` (of `count` pages, drawn in `rect`
/// under its `tab`): the drag and the gap it was let go at. The target registers on every pass such
/// a drag is held, so the cursor takes the pages and the bar marks where they land. The cards are
/// laid out only for a drag, so a grid nobody drags to costs nothing.
fn drop_from_another_file(
    ui: &egui::Ui,
    doc: pdfcraft_engine::DocId,
    grid: egui::Id,
    rect: Rect,
    tab: Option<Rect>,
    count: usize,
    zoom: f64,
) -> Option<(OwnedPageDrag, usize)> {
    let mine = held_page_drag(ui.ctx()).filter(|drag| drag.from != doc)?;
    // The zone holds the grid and the file's tab over it, since a release on either takes the pages
    // and the zone is where craft reads the pointer before asking the target.
    let zone = DropZone::new(ui.layer_id(), tab.map_or(rect, |tab| rect.union(tab)));
    let target = TakesPageDrag { from: grid, cards: page_cards(ui, rect, count, zoom), rect, tab };
    let (at, _) = drag::zone_target(ui, grid.with("pages"), zone, &target)?;
    Some((mine, at))
}

/// The grid for another tab's file: its pages, read here, and the place a page dragged out of the
/// first tab's grid lands — [`TakesPageDrag`] is what takes it, where the bar says.
///
/// The button below the grid does the same move in words, for the pages picked in the first tab, so
/// the move is reachable without a drag as well as by one.
fn other_tab_grid(view: &mut DocView, doc: &pdfcraft_engine::Document, tab: Option<Rect>, active: usize, cx: &mut GridCx<'_>) {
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
    let hint =
        craft::ui::contract::TooltipSpec::new(tl!("Take the pages picked in the first tab out of that file and add them at the end of this one"));
    if Button::new(label).variant(Variant::SECONDARY).enabled(!picked.is_empty()).tooltip(hint).show(cx.ui).clicked() {
        view.pending_action =
            Some(crate::canvas::ViewAction::OrganizeMove { from: view.id, to: doc.id, pages: picked, at: usize::MAX, copy: !source_editable });
        return;
    }
    Text::new(tl!("Or drag a page out of the first tab's grid and let it go here, where it should go.")).show(cx.ui);
    let grid_id = organize_grid_id(view).with(doc.id);
    // This file's picks are kept from pass to pass, so several pages can be dragged at once. They,
    // and a drag in progress, hold page indexes: an edit of the file ends both.
    let picks_id = grid_id.with("picks");
    let generation = doc.edit_generation();
    let kept = cx.ui.data(|d| d.get_temp::<(u64, Selection<usize>)>(picks_id));
    let mut picked_here = match kept {
        Some((then, picks)) if then == generation => picks,
        stale => {
            if stale.is_some() {
                PageThumbnails::cancel_press(cx.ui.ctx(), grid_id);
                clear_drag(cx.ui.ctx());
            }
            Selection::new(Vec::new(), None, None)
        }
    };
    let out = PageThumbnails::new(tl!("Pages"), &pages, &mut picked_here, 0, DataColor::new(egui::Color32::WHITE))
        .id(grid_id)
        .arrangement(ThumbnailArrangement::Organize)
        // Its pages can be picked up: reordered here, or dragged onto another file.
        .editable(doc.allows_assembly())
        .size(&mut *cx.zoom)
        .middle_button(MiddleButton::Pan)
        .show(cx.ui);
    view.middle_scrolling = out.auto_scrolling;
    cx.ui.data_mut(|d| d.insert_temp(picks_id, (generation, picked_here.clone())));
    // This grid takes a page drag held from another file.
    let dropped = drop_from_another_file(cx.ui, doc.id, grid_id, out.response.rect, tab, count, *cx.zoom);

    // The release: Acrobat's drag from one file's page to the other's, with the pages landing at the
    // place the bar marked. The tab strip is drawn before this grid, so a release over a tab has
    // already taken the pages and cleared the drag here: this answers only for a release it left.
    if let Some((drag, at)) = dropped {
        drop_pages_on_tab(view, drag, active, at);
        clear_drag(cx.ui.ctx());
        clear_pending_drop(cx.ui.ctx());
        return;
    }
    // The pages held for this file because its tab was rested on: they are let go here, while craft's
    // session is gone with the grid they were dragged out of. Over the tab they join the file's end;
    // over the cards they take the place between them, as they would have from a live drag.
    let (pointer, released) = cx.ui.ctx().input(|i| (i.pointer.latest_pos(), i.pointer.any_released()));
    if released
        && let Some(pending) = pending_drop_for(cx.ui.ctx(), doc.id)
        && let Some(at) = pointer
    {
        let end = tab.is_some_and(|tab| tab.contains(at));
        let cards = page_cards(cx.ui, out.response.rect, count, *cx.zoom);
        let place = (!end && out.response.rect.contains(at)).then(|| place_of(&cards, at - out.response.rect.min.to_vec2()));
        if let Some(place) = place.or(end.then_some(usize::MAX)) {
            clear_pending_drop(cx.ui.ctx());
            drop_pages_on_tab(view, pending.drag, active, place);
            clear_drag(cx.ui.ctx());
            return;
        }
    }

    let copy = out.drop_target.as_ref().is_some_and(|mv| mv.copy);
    publish_drag(cx.ui.ctx(), doc.id, grid_id, copy);

    for event in out.events {
        match &event {
            // A drag let go in this same grid reorders this file.
            ThumbnailEvent::Reorder(edit) if matches!(edit.phase(), Some(GesturePhase::Commit) | None) => {
                if let Some(mv) = edit.value() {
                    view.pending_action =
                        Some(ViewAction::OrganizeMove { from: doc.id, to: doc.id, pages: mv.keys.clone(), at: mv.to, copy: mv.copy });
                }
            }
            ThumbnailEvent::FilesDropped { insert, files, .. } => {
                view.pending_action = Some(ViewAction::OrganizeDropFiles { to: doc.id, at: *insert, files: files.clone() });
            }
            _ => {}
        }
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
            view.pending_action =
                Some(crate::canvas::ViewAction::OrganizeMove { from: doc.id, to: view.id, pages, at: usize::MAX, copy: !doc.allows_assembly() });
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
    /// A page drag has rested on tab `at`: its file comes forward, and the pages are held for it, so
    /// they land in it when they are let go (in its grid, or over its tab again).
    Held(usize),
}

/// The file tabs over the grid, and what was clicked: a tab, its ×, or the + at the end. This
/// document is the first tab and its × closes Organize, as the grid's own Close does.
fn organize_tabs(
    ui: &mut egui::Ui,
    view: &mut DocView,
    session: &pdfcraft_engine::Session,
    own_name: &str,
    // The shown tab's rect, for the grid to take a release over it: the tab hands the pages to the
    // file's end, and the cursor over it must be the one that takes them.
    shown_tab: &mut Option<Rect>,
) -> Option<TabPick> {
    // The strip follows the session's documents, this view's first; it is synced here so a file
    // opened or closed as a tab joins or leaves it without the Organize code watching for it.
    let open: Vec<(pdfcraft_engine::DocId, String, usize)> = session.docs().iter().map(|d| (d.id, d.name.clone(), d.info.pages.len())).collect();
    let (active, names, docs): (usize, Vec<String>, Vec<pdfcraft_engine::DocId>) = {
        let mut files = std::mem::take(&mut view.organize_files);
        files.sync(view.id, own_name, &open);
        let names = files.files().iter().map(|f| f.name.clone()).collect();
        let docs = files.files().iter().map(|f| f.doc).collect();
        let active = files.active();
        view.organize_files = files;
        (active, names, docs)
    };
    // A held page drag names the file its pages come from; a tab of another file is then a place they
    // can be let go, and it says so as a drop target of that drag — the pointer over it takes the
    // pages instead of refusing them. The drag ends the moment the grid that started it stops being
    // drawn, which is why the tab takes the pages itself: bringing it forward first killed the drag.
    // A press is a new gesture: what an older one held for a tab is not this pointer's any more.
    if ui.ctx().input(|i| i.pointer.any_pressed()) {
        clear_pending_drop(ui.ctx());
    }
    let held = pending_drop(ui.ctx()).map(|pending| pending.drag).or_else(|| held_page_drag(ui.ctx()));
    // Each tab's target is registered under this view's grid id and its own place, so a tab keeps
    // one owner from pass to pass (craft resolves the winner by owner and registration order).
    let owners = organize_grid_id(view).with("organize-tab-drop");
    let mut picked = None;
    // The tab a page drag was let go over, by a target; the strip reads it before its own clicks so a
    // release that lands pages is not also read as a click on the tab.
    let mut dropped = None;
    let mut resting = false;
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
            // Rested on with pages held, the tab asks for its file: it comes forward, and the pages
            // are then let go in its grid — Acrobat's drag from one file's pages to the other's, which
            // is how a file the strip cannot show at once is still reachable.
            let over = ui.ctx().input(|i| i.pointer.latest_pos()).is_some_and(|p| shown.response.rect.contains(p));
            let carried = held.as_ref().is_some_and(|held| docs.get(at).is_some_and(|doc| *doc != held.from));
            // The file already in front has nothing to bring forward: asking again would skip its
            // grid for a pass, under the drag it should be taking.
            if over && carried && at != active && ui.ctx().input(|i| i.pointer.any_down()) {
                resting = true;
                // A pointer at rest sends no events: ask for the pass that brings the file forward.
                ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(SPRING_LOAD));
                if spring_loaded(ui.ctx(), at) {
                    picked = Some(TabPick::Held(at));
                }
            }
            // The tab that is holding the drag says where the pages will land, so a file that came
            // forward while the pages were held still shows it took them.
            if docs.get(at).is_some_and(|doc| pending_drop_for(ui.ctx(), *doc).is_some()) {
                ui.painter().rect_stroke(
                    shown.response.rect,
                    egui::CornerRadius::same(2),
                    egui::Stroke::new(2.0, TAKING_BLUE),
                    egui::StrokeKind::Inside,
                );
            }
            let closing = IconButton::new(IconId::new("close"))
                .label(if at == 0 { tl!("Close Organize pages") } else { tl!("Close this file's tab") })
                .show(ui);
            let tab_and_close = shown.response.rect.union(closing.response.rect);
            // The tab takes a page drag held from another file: the mark is the tab itself, and the
            // release hands the pages to that file's end — Acrobat's drag of one file's pages onto the
            // other's tab.
            if held.as_ref().is_some_and(|held| docs.get(at).is_some_and(|doc| *doc != held.from)) {
                let zone = DropZone::new(ui.layer_id(), tab_and_close);
                let target = TabDrop { at, rect: tab_and_close };
                if let Some(at) = drag::zone_target(ui, owners.with(at), zone, &target) {
                    dropped = Some(at);
                }
            }
            if closing.clicked() {
                picked = Some(TabPick::Close(at));
            }
        }
        if IconButton::new(IconId::new("plus")).label(tl!("Add a file to Organize")).show(ui).clicked() {
            picked = Some(TabPick::Add);
        }
    });
    if !resting {
        ui.ctx().memory_mut(|m| m.data.remove::<(usize, f64)>(egui::Id::unique(HOVER_KEY)));
    }
    if let Some(at) = dropped {
        return Some(TabPick::DropOn(at));
    }
    picked
}

/// Where a running page drag is held, in egui's own memory: the grid that started it stores it
/// each pass of the drag and forgets it when the button comes up, and the tab strip reads it as the
/// pointer lets go over a tab. Keyed by nothing else, since only one drag runs at a time.
const DRAG_KEY: &str = "organize-page-drag";

/// Publish the pages `drag` carries as the drag in progress, which the tab strip reads.
pub(crate) fn hold_drag(ctx: &egui::Context, drag: OwnedPageDrag) {
    ctx.memory_mut(|m| m.data.insert_temp(egui::Id::unique(DRAG_KEY), drag));
}

/// The pages the drag in progress carries, if any.
///
/// craft's own drag session names the rows and the collection they were grabbed in, and it runs
/// from the grab to the release wherever the pointer goes, so a tab bar, drawn before the grid that
/// started it, reads the drag it is about to receive. The note in egui's memory says which file
/// those rows are pages of: the grid publishes it while the drag runs.
pub(crate) fn dragged_pages(ctx: &egui::Context, list: egui::Id) -> Option<OwnedPageDrag> {
    let rows = drag::active::<ListDrag<usize>>(ctx).filter(|rows| rows.list == list)?;
    ctx.memory(|m| m.data.get_temp::<OwnedPageDrag>(egui::Id::unique(DRAG_KEY))).filter(|held| held.pages == rows.keys)
}

/// The drag a grid holds in this pass, whatever grid started it: the note the dragging grid publishes,
/// read by the tab strip so a tab can take the pages. Unlike [`dragged_pages`] it does not need the
/// list's id, so a strip drawn before the grid that starts the drag still finds it.
pub(crate) fn held_page_drag(ctx: &egui::Context) -> Option<OwnedPageDrag> {
    let rows = drag::active::<ListDrag<usize>>(ctx)?;
    ctx.memory(|m| m.data.get_temp::<OwnedPageDrag>(egui::Id::unique(DRAG_KEY))).filter(|held| held.pages == rows.keys)
}

/// A page drag let go over another file's tab once that file had come forward: the pages and the
/// file that takes them.
///
/// Bringing a file forward during a drag ends craft's drag session, because the grid that started it
/// stops being drawn. The drop would then be lost on the way — the pointer is already over the file
/// the pages were meant for. So the tab strip keeps the move here while the button is still down and
/// makes it when the button comes up, wherever the pointer is by then: the pages go to the file whose
/// tab was held, which is what holding them over it asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
struct PendingTabDrop {
    /// The document the pages join, at its end.
    to: pdfcraft_engine::DocId,
    /// The pages and the file they came from.
    drag: OwnedPageDrag,
}

const PENDING_KEY: &str = "organize-page-drop-tab";

/// Keep `drag` as the move onto `to`'s file, made when the button comes up.
fn hold_pending_drop(ctx: &egui::Context, to: pdfcraft_engine::DocId, drag: OwnedPageDrag) {
    ctx.memory_mut(|m| m.data.insert_temp(egui::Id::unique(PENDING_KEY), PendingTabDrop { to, drag }));
}

/// The move held for a tab, if one is.
fn pending_drop(ctx: &egui::Context) -> Option<PendingTabDrop> {
    ctx.memory(|m| m.data.get_temp::<PendingTabDrop>(egui::Id::unique(PENDING_KEY)))
}

/// The move held for the file `to`'s tab, if one is.
fn pending_drop_for(ctx: &egui::Context, to: pdfcraft_engine::DocId) -> Option<PendingTabDrop> {
    pending_drop(ctx).filter(|pending| pending.to == to)
}

/// Forget the move held for a tab: the drag was let go elsewhere, or another drag replaced it.
fn clear_pending_drop(ctx: &egui::Context) {
    ctx.memory_mut(|m| m.data.remove::<PendingTabDrop>(egui::Id::unique(PENDING_KEY)));
}

/// How long a dragged page rests on a tab before that file comes forward, in seconds. Acrobat's dwell
/// is about this long: long enough not to drive by a tab on the way somewhere else.
const SPRING_LOAD: f64 = 0.45;

const HOVER_KEY: &str = "organize-drag-hover-tab";

/// Whether the drag has rested on tab `at` for long enough to bring its file forward, marking the tab
/// as the one rested on since now.
fn spring_loaded(ctx: &egui::Context, at: usize) -> bool {
    let now = ctx.input(|i| i.time);
    let since = ctx.memory(|m| m.data.get_temp::<(usize, f64)>(egui::Id::unique(HOVER_KEY)));
    let since = match since {
        Some((rested, since)) if rested == at => since,
        _ => {
            ctx.memory_mut(|m| m.data.insert_temp(egui::Id::unique(HOVER_KEY), (at, now)));
            return false;
        }
    };
    if now - since >= SPRING_LOAD {
        // The file comes forward once per rest, not on every pass of it: the next pass would ask
        // again, and the strip would keep re-activating the tab the pointer rests on.
        ctx.memory_mut(|m| m.data.remove::<(usize, f64)>(egui::Id::unique(HOVER_KEY)));
        return true;
    }
    false
}

/// Forget the drag: its pages landed, or the button came up away from a tab.
pub(crate) fn clear_drag(ctx: &egui::Context) {
    ctx.memory_mut(|m| m.data.remove::<OwnedPageDrag>(egui::Id::unique(DRAG_KEY)));
    ctx.memory_mut(|m| m.data.remove::<(usize, f64)>(egui::Id::unique(HOVER_KEY)));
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
    let arrangement =
        craft::ui::tile_grid::arrange(&aspects, &groups, grid.width(), craft::ui::tile_grid::Tiling::cards(side, 0.85), spacing, around);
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
    // Read before the strip: the strip answers with the move when a drop lands, and the pages have to
    // be taken from the drag it read. A page drag names the grid it started in, and the note in memory
    // names the file those rows are pages of; the grid publishes it while the pointer is over it, so
    // the strip has the file the pages come from even once that grid is gone. Pages already held for a
    // tab are kept in their own note, which outlives craft's session. The drag session outlives the
    // release by a pass, so the strip, drawn first, finds the drag on the pass the pointer comes up.
    let dragged = pending_drop(cx.ui.ctx()).map(|pending| pending.drag).or_else(|| {
        let list = drag::active::<ListDrag<usize>>(cx.ui.ctx())?.list;
        dragged_pages(cx.ui.ctx(), list)
    });
    let mut shown_tab = None;
    if let Some(picked) = organize_tabs(cx.ui, view, cx.session, &own_name, &mut shown_tab) {
        match picked {
            TabPick::Show(at) => {
                resolve_tab(view, at);
                return;
            }
            TabPick::Held(at) => {
                // The pages are held for that file while the button stays down, and its grid comes
                // forward, where they are let go. A drag still running ends with the grid it started
                // in, so the pages are kept here rather than read again: the release is theirs.
                if let Some(drag) = dragged
                    && let Some(to) = view.organize_files.files().get(at).map(|f| f.doc)
                    && to != drag.from
                {
                    hold_pending_drop(cx.ui.ctx(), to, drag);
                }
                resolve_tab(view, at);
                return;
            }
            TabPick::Add => view.pending_action = Some(ViewAction::OrganizeAddFiles),
            TabPick::DropOn(at) => {
                // The release handed the pages to that file, at its end. The note names the file they
                // came from, which may be this one or a tab the drag started in.
                if let Some(drag) = dragged {
                    drop_pages_on_tab(view, drag, at, usize::MAX);
                    // The strip shows this document: the grid comes back to it, where the pages are
                    // to be counted without the ones that left, as the file is now.
                    view.organize_files.activate(0);
                    clear_pending_drop(cx.ui.ctx());
                    clear_drag(cx.ui.ctx());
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
        let active = view.organize_files.active();
        other_tab_grid(view, d, shown_tab, active, cx);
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
    // The middle button drags the grid, as it does in Acrobat's Organize, and as it does in another
    // file's grid here. Linux's page view latches its auto-scroll instead (`app/prefs.rs`), which in a
    // grid of thumbnails left a ring standing where the press was — far from the pointer the moment
    // it moved — and scrolled the grid on its own. A grid is dragged, not coasted.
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
        .middle_button(MiddleButton::Pan)
        .invert_middle(cx.invert_middle)
        .reveal(reveal)
        .show(cx.ui);
    if !seeded || shown.items != [current] {
        view.selected = shown;
    }
    view.middle_scrolling = out.auto_scrolling;

    // A drag from another file's grid, still running since that file was brought to the back.
    if let Some((drag, at)) = drop_from_another_file(cx.ui, view.id, id, out.response.rect, shown_tab, n, *cx.zoom) {
        drop_pages_on_tab(view, drag, 0, at);
        clear_drag(cx.ui.ctx());
        clear_pending_drop(cx.ui.ctx());
        return;
    }

    // Pages dragged out of another file's grid land here too: held over this file's tab, that file
    // comes forward and the pages wait for the button to come up, which ends craft's own drag. They
    // join this file at its end over the tab, or between the cards where they are let go.
    let (pointer, released) = cx.ui.ctx().input(|i| (i.pointer.latest_pos(), i.pointer.any_released()));
    if released
        && let Some(pending) = pending_drop_for(cx.ui.ctx(), view.id)
        && pending.drag.from != view.id
        && let Some(at) = pointer
    {
        let end = shown_tab.is_some_and(|tab| tab.contains(at));
        let cards = page_cards(cx.ui, out.response.rect, n, *cx.zoom);
        let place = (!end && out.response.rect.contains(at)).then(|| place_of(&cards, at - out.response.rect.min.to_vec2()));
        if let Some(place) = place.or(end.then_some(usize::MAX)) {
            clear_pending_drop(cx.ui.ctx());
            drop_pages_on_tab(view, pending.drag, 0, place);
            clear_drag(cx.ui.ctx());
            return;
        }
    }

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

    let copy = out.drop_target.as_ref().is_some_and(|mv| mv.copy);
    publish_drag(cx.ui.ctx(), view.id, id, copy);
}

/// Publish what a grid's running drag carries, so the tabs can take a release over another file as
/// a move into it. The rows are craft's drag session, live from the grab to the release; `copy` is
/// the move the release would make over the grid itself. Held, it is what the tabs read next pass;
/// let go, the session ends and the note goes with it.
fn publish_drag(ctx: &egui::Context, from: pdfcraft_engine::DocId, grid: egui::Id, copy: bool) {
    let held = ctx.input(|i| i.pointer.any_down());
    match drag::active::<ListDrag<usize>>(ctx).filter(|_| held) {
        Some(rows) if rows.list == grid => hold_drag(ctx, OwnedPageDrag { from, pages: rows.keys.clone(), copy }),
        // Another grid's drag, still running with its file brought to the back: its note stays.
        Some(_) => {}
        // Only the drag's note: pages held for a tab have no live drag, and the tabs still spring.
        None => ctx.memory_mut(|m| m.data.remove::<OwnedPageDrag>(egui::Id::unique(DRAG_KEY))),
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
