//! A document edit cancels an Organize drag before old page indices can be used.

use crate::support::AppHarness as _;
use egui::{Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use pdfcraft_engine::{AddedText, Edit, Session};
use pdfcraft_render::{PageRenderer, RenderRequest, RequestKind};
use pdfcraft_ui_egui::PdfCraftApp;

fn document(prefix: &str) -> std::sync::Arc<Vec<u8>> {
    // Use the engine's synthetic document builder rather than another PDF serializer.
    let mut session = Session::new();
    let bytes = session.create_blank(200.0, 300.0, 4).unwrap();
    let id = session.open("pages.pdf", None, bytes, None).unwrap();
    for page in 0..4 {
        session
            .apply(
                id,
                Edit::AddText {
                    page,
                    text: AddedText { text: format!("{prefix} {}", page + 1), rect: [20.0, 120.0, 180.0, 150.0], ..Default::default() },
                },
            )
            .unwrap();
    }
    session.save_bytes(id).unwrap()
}

fn organize() -> Harness<'static, PdfCraftApp> {
    let bytes = document("Page");
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_eframe(move |cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        {
            let mut app = crate::control::new_app();
            app.set_option(&egui::Context::default(), "language", "en").unwrap();
            app.open_bytes(&egui::Context::default(), "pages.pdf", None, bytes.as_ref().clone()).unwrap();
            app.set_option(&egui::Context::default(), "organize", "on").unwrap();
            app
        }
    });
    h.run_steps(4);
    assert_eq!(page_texts(h.state()), ["Page 1", "Page 2", "Page 3", "Page 4"]);
    h
}

#[test]
fn selected_pages_keep_actions_without_pointer_hover() {
    let mut h = organize();
    h.state_mut().views[0].select_pages(&[1, 2]);
    h.hover_at(Pos2::new(10.0, 10.0));
    h.run_steps(4);
    for page in [2, 3] {
        for action in ["Rotate page {label} counterclockwise", "Rotate page {label} clockwise", "Delete page {label}"] {
            let label = action.replace("{label}", &page.to_string());
            assert!(h.query_by_label(&label).is_some(), "selected page action is missing: {label}");
        }
    }
}

#[test]
fn organize_header_paints_a_close_label() {
    let h = organize();
    assert!(
        h.output()
            .shapes
            .iter()
            .any(|shape| { matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == "Close" && !text.galley.elided) }),
        "the Organize header must show the Close label"
    );
}

fn page_texts(app: &PdfCraftApp) -> Vec<String> {
    let doc = app.session.get(app.views[0].id).unwrap();
    let mut renderer = PageRenderer::new(doc.bytes.clone(), Default::default());
    (0..renderer.page_count())
        .map(|page| {
            renderer
                .render(RenderRequest { page, kind: RequestKind::Text, scale: 1.0, ..Default::default() })
                .text
                .unwrap()
                .plain_text()
                .trim()
                .to_string()
        })
        .collect()
}

/// Organize copies pages as a file manager copies files: Option on macOS, Ctrl elsewhere.
fn copy_modifier(h: &Harness<'static, PdfCraftApp>, copying: bool) -> Modifiers {
    match (copying, h.ctx.os() == egui::os::OperatingSystem::Mac) {
        (false, _) => Modifiers::NONE,
        (true, true) => Modifiers::ALT,
        // Ctrl as a keyboard sends it off macOS: the command key too.
        (true, false) => Modifiers { ctrl: true, command: true, ..Modifiers::NONE },
    }
}

fn start_drag(h: &mut Harness<'static, PdfCraftApp>, copying: bool) -> (Pos2, Modifiers) {
    let from = h.get_by_label("Page 1").rect().center();
    let to = h.get_by_label("Page 3").rect().right_center() - egui::vec2(10.0, 0.0);
    let modifiers = copy_modifier(h, copying);
    h.event(egui::Event::ModifiersChanged(modifiers));
    h.hover_at(from);
    h.run_steps(1);
    h.event(egui::Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers });
    h.run_steps(1);
    for step in 1..=5 {
        h.hover_at(from + (to - from) * (step as f32 / 5.0));
        h.run_steps(1);
    }
    (to, modifiers)
}

fn release(h: &mut Harness<'static, PdfCraftApp>, to: Pos2, modifiers: Modifiers) {
    h.event(egui::Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers });
    h.run_steps(4);
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    h.run_steps(1);
}

fn assert_saved_order(h: &Harness<'static, PdfCraftApp>, expected: &[&str]) {
    let app = h.state();
    let bytes = app.session.save_bytes(app.views[0].id).unwrap();
    let mut reopened = crate::control::new_app();
    reopened.open_bytes(&egui::Context::default(), "saved.pdf", None, bytes.as_ref().clone()).unwrap();
    assert_eq!(page_texts(&reopened), expected, "save/reopen preserves the post-edit order");
}

fn check_undo_cancels_drag(copying: bool) {
    let mut h = organize();
    let ctx_h = h.ctx.clone();
    assert!(h.state_mut().apply_edit(&ctx_h, Edit::MovePages { pages: vec![0], to: 3 }));
    h.run_steps(2);
    assert_eq!(page_texts(h.state()), ["Page 2", "Page 3", "Page 4", "Page 1"]);
    let (to, modifiers) = start_drag(&mut h, copying);
    // The source index now belongs to Page 2. Undo changes it back to Page 1.
    h.undo();
    h.run_steps(2);
    assert_eq!(page_texts(h.state()), ["Page 1", "Page 2", "Page 3", "Page 4"]);
    h.hover_at(to - egui::vec2(1.0, 0.0));
    h.run_steps(2);
    release(&mut h, to, modifiers);
    let expected = ["Page 1", "Page 2", "Page 3", "Page 4"];
    assert_eq!(page_texts(h.state()), expected, "releasing the old drag must not move or copy a different page");
    assert_eq!(h.state().session.get(h.state().views[0].id).unwrap().can_redo(), Some("Move page"), "the cancelled gesture leaves Redo available");
    assert_saved_order(&h, &expected);
    h.redo();
    h.run_steps(2);
    assert_eq!(page_texts(h.state()), ["Page 2", "Page 3", "Page 4", "Page 1"], "the preserved Redo still applies the original edit");
    h.undo();
    h.run_steps(2);
    assert_eq!(page_texts(h.state()), expected);

    // Cancellation must not disable the next ordinary drag or its history.
    let (to, modifiers) = start_drag(&mut h, copying);
    release(&mut h, to, modifiers);
    let changed = if copying { vec!["Page 1", "Page 2", "Page 3", "Page 1", "Page 4"] } else { vec!["Page 2", "Page 3", "Page 1", "Page 4"] };
    assert_eq!(page_texts(h.state()), changed);
    h.undo();
    h.run_steps(2);
    assert_eq!(page_texts(h.state()), expected);
    h.redo();
    h.run_steps(2);
    assert_eq!(page_texts(h.state()), changed);
    assert_saved_order(&h, &changed);
}

#[test]
fn undo_cancels_an_organize_move_before_pointer_release() {
    check_undo_cancels_drag(false);
}

#[test]
fn undo_cancels_an_organize_copy_before_pointer_release() {
    check_undo_cancels_drag(true);
}

#[test]
fn redo_cancels_an_organize_drag_before_pointer_release() {
    let mut h = organize();
    let ctx_h = h.ctx.clone();
    assert!(h.state_mut().apply_edit(&ctx_h, Edit::MovePages { pages: vec![0], to: 3 }));
    h.undo();
    h.run_steps(2);
    let (to, modifiers) = start_drag(&mut h, false);
    h.redo();
    h.run_steps(2);
    release(&mut h, to, modifiers);
    let expected = ["Page 2", "Page 3", "Page 4", "Page 1"];
    assert_eq!(page_texts(h.state()), expected, "Redo cancels the old drag even though its source index remains valid");
    assert_saved_order(&h, &expected);
}

#[test]
fn deleting_a_page_cancels_an_organize_drag_before_pointer_release() {
    let mut h = organize();
    let (to, modifiers) = start_drag(&mut h, false);
    let ctx_h = h.ctx.clone();
    assert!(h.state_mut().apply_edit(&ctx_h, Edit::DeletePages { pages: vec![0] }));
    h.run_steps(2);
    release(&mut h, to, modifiers);
    let expected = ["Page 2", "Page 3", "Page 4"];
    assert_eq!(page_texts(h.state()), expected, "a page edit cancels the old drag before indices shift");
    assert_saved_order(&h, &expected);
}

/// Replacement already starts a fresh view; valid old indices must not survive its reset.
#[test]
fn replacing_a_document_cancels_an_organize_drag_before_pointer_release() {
    let mut h = organize();
    let (to, modifiers) = start_drag(&mut h, false);
    let bytes = document("Replacement");
    let ctx = h.ctx.clone();
    let app = h.state_mut();
    let id = app.views[0].id;
    app.session.reload(id, bytes).unwrap();
    let info = &app.session.get(id).unwrap().info;
    app.views[0].document_replaced(&ctx, info);
    let expected = ["Replacement 1", "Replacement 2", "Replacement 3", "Replacement 4"];
    assert_eq!(page_texts(h.state()), expected, "the new content replaces all four pages before release");
    h.run_steps(2);
    release(&mut h, to, modifiers);
    assert_eq!(page_texts(h.state()), expected, "releasing the old drag must not reorder replacement pages");
    assert_saved_order(&h, &expected);
}

/// Organize with a second file open in its strip: this one's pages first, and the other file's tab
/// next to them, where a drag of this file's pages can be let go.
fn organize_two_files() -> (Harness<'static, PdfCraftApp>, egui::Rect) {
    let own = document("Page");
    let other = document("Other");
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_eframe(move |cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        let mut app = crate::control::new_app();
        app.set_option(&egui::Context::default(), "language", "en").unwrap();
        app.open_bytes(&egui::Context::default(), "pages.pdf", None, own.as_ref().clone()).unwrap();
        app.open_bytes(&egui::Context::default(), "other.pdf", None, other.as_ref().clone()).unwrap();
        // Organize on the first document, with the other one open beside it as its strip's second tab.
        app.active = Some(0);
        app.set_option(&egui::Context::default(), "organize", "on").unwrap();
        app
    });
    h.run_steps(6);
    // The document tab in the window's strip is named the same, and it stands at the top: the
    // Organize tab is the one further down, in the page area.
    let mut tabs: Vec<egui::Rect> = h.get_all_by_label("other.pdf").map(|node| node.rect()).collect();
    tabs.sort_by(|a, b| a.top().total_cmp(&b.top()));
    let tab = tabs.pop().expect("the other file's tab");

    (h, tab)
}

#[test]
fn a_page_dropped_on_another_file_tab_joins_that_file_and_leaves_this_one() {
    let (mut h, tab) = organize_two_files();
    let before = page_texts(h.state()).len();
    let from = h.get_by_label("Page 1").rect().center();
    let to = tab.center();
    let modifiers = copy_modifier(&h, false);
    h.event(egui::Event::ModifiersChanged(modifiers));
    h.hover_at(from);
    h.run_steps(1);
    h.event(egui::Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers });
    h.run_steps(1);
    for step in 1..=5 {
        h.hover_at(from + (to - from) * (step as f32 / 5.0));
        h.run_steps(1);
    }
    // The tab takes the pages: the cursor over it is one that takes them, not the forbidden one.
    assert!(
        h.output().platform_output.cursor_icon != egui::CursorIcon::NotAllowed,
        "a page held over another file's tab must not show the forbidden cursor"
    );
    release(&mut h, to, modifiers);
    let pages = page_texts(h.state());
    assert_eq!(pages.len(), before - 1, "the page left this file: {pages:?}");
    assert!(!pages.contains(&"Page 1".to_string()), "the dragged page is gone from this file: {pages:?}");
    // The other file has it now, at its end.
    let app = h.state();
    let other = app.session.docs().iter().find(|d| d.name == "other.pdf").map(|d| d.id).unwrap();
    let bytes = app.session.save_bytes(other).unwrap();
    let mut reopened = crate::control::new_app();
    reopened.open_bytes(&egui::Context::default(), "other.pdf", None, bytes.as_ref().clone()).unwrap();
    assert!(page_texts(&reopened).contains(&"Page 1".to_string()), "the other file took the page at its end");
}

#[test]
fn organize_does_not_latch_a_middle_button_auto_scroll() {
    let (mut h, _) = organize_two_files();
    let at = h.get_by_label("Page 2").rect().center();
    let modifiers = Modifiers::NONE;
    h.hover_at(at);
    h.run_steps(1);
    h.event(egui::Event::PointerButton { pos: at, button: PointerButton::Middle, pressed: true, modifiers });
    h.run_steps(1);
    h.hover_at(at + egui::vec2(40.0, 60.0));
    h.run_steps(2);
    // No ring left standing where the press was, and nothing scrolling on its own.
    assert!(!h.state().views[0].auto_scrolling(), "Organize's grid is dragged by the middle button, not auto-scrolled");
    h.event(egui::Event::PointerButton { pos: at + egui::vec2(40.0, 60.0), button: PointerButton::Middle, pressed: false, modifiers });
    h.run_steps(2);
}

/// Press at `from`, drag to `to`, rest there for `rest` frames (egui_kittest steps 1/4 s), and let go.
fn drag_and_release(h: &mut Harness<'static, PdfCraftApp>, from: Pos2, to: Pos2, rest: usize) -> Vec<egui::CursorIcon> {
    let modifiers = copy_modifier(h, false);
    h.event(egui::Event::ModifiersChanged(modifiers));
    h.hover_at(from);
    h.run_steps(1);
    h.event(egui::Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers });
    h.run_steps(1);
    for step in 1..=5 {
        h.hover_at(from + (to - from) * (step as f32 / 5.0));
        h.run_steps(1);
    }
    let mut cursors = Vec::new();
    for _ in 0..rest {
        h.run_steps(1);
        cursors.push(h.output().platform_output.cursor_icon);
    }
    release(h, to, modifiers);
    cursors
}

fn texts_of(app: &PdfCraftApp, name: &str) -> Vec<String> {
    let id = app.session.docs().iter().find(|d| d.name == name).unwrap().id;
    let bytes = app.session.save_bytes(id).unwrap();
    let mut reopened = crate::control::new_app();
    reopened.open_bytes(&egui::Context::default(), name, None, bytes.as_ref().clone()).unwrap();
    page_texts(&reopened)
}

/// The pages of the other file join this one when dragged out of its grid onto this file's tab.
#[test]
fn a_page_dragged_from_another_file_onto_the_first_tab_moves_here() {
    let (mut h, tab) = organize_two_files();
    click(&mut h, tab.center());
    h.run_steps(4);
    let mut own: Vec<egui::Rect> = h.get_all_by_label("pages.pdf").map(|node| node.rect()).collect();
    own.sort_by(|a, b| a.top().total_cmp(&b.top()));
    let own = own.pop().expect("this file's tab");
    let from = h.get_by_label("Page 1").rect().center();
    let cursors = drag_and_release(&mut h, from, own.center(), 1);
    assert!(!cursors.contains(&egui::CursorIcon::NotAllowed), "{cursors:?}");
    assert_eq!(texts_of(h.state(), "pages.pdf"), ["Page 1", "Page 2", "Page 3", "Page 4", "Other 1"]);
    assert_eq!(texts_of(h.state(), "other.pdf"), ["Other 2", "Other 3", "Other 4"]);
}

/// Resting on the other file's tab brings it forward; the pages land in its grid.
#[test]
fn a_page_held_over_a_tab_lands_in_that_files_grid() {
    let (mut h, tab) = organize_two_files();
    let from = h.get_by_label("Page 1").rect().center();
    let modifiers = Modifiers::NONE;
    h.hover_at(from);
    h.run_steps(1);
    h.event(egui::Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers });
    h.run_steps(1);
    for step in 1..=5 {
        h.hover_at(from + (tab.center() - from) * (step as f32 / 5.0));
        h.run_steps(1);
    }
    h.run_steps(8);
    let target = h.get_by_label("Page 2").rect().left_center() + egui::vec2(10.0, 0.0);
    h.hover_at(target);
    h.run_steps(3);
    assert_ne!(h.output().platform_output.cursor_icon, egui::CursorIcon::NotAllowed, "the other grid takes the pages");
    release(&mut h, target, modifiers);
    assert_eq!(texts_of(h.state(), "other.pdf"), ["Other 1", "Page 1", "Other 2", "Other 3", "Other 4"]);
    assert_eq!(texts_of(h.state(), "pages.pdf"), ["Page 2", "Page 3", "Page 4"]);
}

/// Another file's grid reorders its own pages too.
#[test]
fn another_files_grid_reorders_its_own_pages() {
    let (mut h, tab) = organize_two_files();
    click(&mut h, tab.center());
    h.run_steps(4);
    let from = h.get_by_label("Page 1").rect().center();
    let to = h.get_by_label("Page 3").rect().right_center() - egui::vec2(10.0, 0.0);
    drag_and_release(&mut h, from, to, 1);
    assert_eq!(texts_of(h.state(), "other.pdf"), ["Other 2", "Other 3", "Other 1", "Other 4"]);
    assert_eq!(texts_of(h.state(), "pages.pdf"), ["Page 1", "Page 2", "Page 3", "Page 4"]);
}

fn click(h: &mut Harness<'static, PdfCraftApp>, at: Pos2) {
    h.hover_at(at);
    h.run_steps(1);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(1);
    }
}

/// The window's document tabs and a file tab's × take the pages too, with no forbidden cursor.
#[test]
fn a_page_dropped_on_a_window_tab_or_a_tabs_close_button_joins_that_file() {
    for close_button in [false, true] {
        let (mut h, _) = organize_two_files();
        let to = if close_button {
            h.get_by_label("Close this file's tab").rect().center()
        } else {
            let mut tabs: Vec<egui::Rect> = h.get_all_by_label("other.pdf").map(|node| node.rect()).collect();
            tabs.sort_by(|a, b| a.top().total_cmp(&b.top()));
            tabs[0].center()
        };
        let from = h.get_by_label("Page 1").rect().center();
        let cursors = drag_and_release(&mut h, from, to, 1);
        assert!(!cursors.contains(&egui::CursorIcon::NotAllowed), "{cursors:?}");
        assert_eq!(texts_of(h.state(), "pages.pdf"), ["Page 2", "Page 3", "Page 4"]);
        assert_eq!(texts_of(h.state(), "other.pdf"), ["Other 1", "Other 2", "Other 3", "Other 4", "Page 1"]);
    }
}

/// The same the other way: from the other file, resting on this file's tab, into its grid.
#[test]
fn a_page_from_another_file_held_over_the_first_tab_lands_in_this_grid() {
    let (mut h, tab) = organize_two_files();
    click(&mut h, tab.center());
    h.run_steps(4);
    let mut own: Vec<egui::Rect> = h.get_all_by_label("pages.pdf").map(|node| node.rect()).collect();
    own.sort_by(|a, b| a.top().total_cmp(&b.top()));
    let own = own.pop().expect("this file's tab").center();
    let from = h.get_by_label("Page 1").rect().center();
    h.hover_at(from);
    h.run_steps(1);
    h.event(egui::Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(1);
    for step in 1..=5 {
        h.hover_at(from + (own - from) * (step as f32 / 5.0));
        h.run_steps(1);
    }
    h.run_steps(8);
    let target = h.get_by_label("Page 2").rect().left_center() + egui::vec2(10.0, 0.0);
    h.hover_at(target);
    h.run_steps(3);
    assert_ne!(h.output().platform_output.cursor_icon, egui::CursorIcon::NotAllowed, "this grid takes the pages");
    release(&mut h, target, Modifiers::NONE);
    assert_eq!(texts_of(h.state(), "pages.pdf"), ["Page 1", "Other 1", "Page 2", "Page 3", "Page 4"]);
    assert_eq!(texts_of(h.state(), "other.pdf"), ["Other 2", "Other 3", "Other 4"]);
}
