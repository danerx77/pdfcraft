//! Source ▸ File's picture in the watermark and background preview: rendered off the UI thread
//! the way OK brings the file in ([`pdfcraft_engine::mark_picture`]), laid out where OK puts it,
//! and drawn on top of the page or behind it.

use std::sync::{Arc, Mutex};

use craft::behavior::CanvasTransform;
use craft::host::queue::{JobQueue, Priority};
use craft::ui::patterns::form_dialogs::PreviewState;
use egui::emath::Rot2;
use egui::{Color32, Rect, Vec2, pos2, vec2};
use pdfcraft_engine::{DocId, MarkKind, UnmarkedPages};

/// Pixels along the longer side of the picture as rendered for the preview, whose page is at
/// most 190 points across: sharp on a screen of more than twice that density.
pub(super) const PICTURE_SIDE: u32 = 512;

/// The picture as the engine rendered it, checked: made on a job, uploaded on the UI thread.
pub(super) struct Rendered {
    picture: pdfcraft_engine::MarkPicture,
    pixels: [usize; 2],
}

impl Rendered {
    /// A raster that doesn't add up, or is larger than asked for, is refused, never uploaded.
    pub(super) fn new(picture: pdfcraft_engine::MarkPicture) -> Result<Self, String> {
        let [w, h] = [picture.width, picture.height].map(|v| v as usize);
        // A pixel over for rounding.
        let side = PICTURE_SIDE as usize + 1;
        if w == 0 || h == 0 || w > side || h > side {
            return Err(format!("the picture came back {w}×{h} pixels"));
        }
        if w.checked_mul(h).and_then(|n| n.checked_mul(4)) != Some(picture.rgba.len()) {
            return Err("the picture came back incomplete".into());
        }
        Ok(Self { picture, pixels: [w, h] })
    }
}

/// The picture, uploaded.
#[derive(Clone)]
pub(super) struct Picture {
    tex: egui::TextureHandle,
    /// Its size in points, which OK fits to the page.
    size: (f64, f64),
}

impl Picture {
    pub(super) fn upload(ctx: &egui::Context, r: Rendered) -> Self {
        let image = crate::canvas::texture_image(r.pixels, r.picture.rgba);
        let tex = ctx.load_texture("mark-file-picture", image, egui::TextureOptions::LINEAR);
        Self { tex, size: r.picture.size }
    }
}

/// The file (by identity) and page (0-based) a picture is rendered for.
#[derive(Clone)]
pub(super) struct FileKey {
    pub(super) bytes: Arc<Vec<u8>>,
    pub(super) page: usize,
}

impl PartialEq for FileKey {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.bytes, &other.bytes) && self.page == other.page
    }
}

impl Eq for FileKey {}

impl std::hash::Hash for FileKey {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        Arc::as_ptr(&self.bytes).hash(h);
        self.page.hash(h);
    }
}

/// Where the preview draws the picture: over the page; behind its content, over white paper and
/// under the page on a transparent sheet ([`Glass`]), which covers it wherever the page paints;
/// or not at all, because the page's own backdrop will hide it after OK.
#[derive(Clone, Copy)]
pub(super) enum Layer {
    Over,
    Behind(egui::TextureId),
    Hidden,
}

/// A picture mark as OK draws it: its scale relative to the page, its turn (degrees
/// counter-clockwise), its offset from the page centre (points, right and up) and its opacity.
#[derive(Clone, Copy)]
pub(super) struct PictureMark<'a> {
    pub(super) picture: &'a Picture,
    pub(super) scale: f64,
    pub(super) rotation: f64,
    pub(super) offset: [f64; 2],
    pub(super) opacity: f64,
}

impl<'a> PictureMark<'a> {
    /// Laid out on the page drawn as `page`, at `s` pixels a point, where `picture` in
    /// `pdfcraft-edit` puts it: fitted to the page at its scale, centred plus its offset, turned.
    fn place(self, page: Rect, s: f32) -> Placed<'a> {
        let finite = |v: f64| if v.is_finite() { v } else { 0.0 };
        let (w, h) = (f64::from(page.width() / s), f64::from(page.height() / s));
        let (sw, sh) = (self.picture.size.0.max(0.01), self.picture.size.1.max(0.01));
        let k = (w / sw).min(h / sh) * if self.scale.is_finite() && self.scale > 0.0 { self.scale } else { 1.0 };
        let centre = page.center() + vec2(finite(self.offset[0]) as f32 * s, -finite(self.offset[1]) as f32 * s);
        Placed {
            picture: self.picture,
            rect: Rect::from_center_size(centre, vec2((sw * k) as f32 * s, (sh * k) as f32 * s)),
            // Counter-clockwise on the page is clockwise-negative on screen.
            turn: Rot2::from_angle(-(finite(self.rotation) as f32).to_radians()),
            opacity: if self.opacity.is_finite() { self.opacity.clamp(0.0, 1.0) as f32 } else { 1.0 },
        }
    }

    /// Draws the mark on the page drawn as `page` at `s` pixels a point, with `painter`, kept to
    /// the page: OK crops a mark at the page edge.
    pub(super) fn paint(self, painter: &egui::Painter, page: Rect, s: f32, layer: Layer) {
        let painter = painter.with_clip_rect(painter.clip_rect().intersect(page));
        let placed = self.place(page, s);
        match layer {
            Layer::Over => {
                painter.add(placed.mesh());
            }
            Layer::Behind(glass) => {
                let full = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                let mut paper = egui::Mesh::default();
                paper.add_colored_rect(page, Color32::WHITE);
                painter.add(paper);
                painter.add(placed.mesh());
                let mut sheet = egui::Mesh::with_texture(glass);
                sheet.add_rect_with_uv(page, full, Color32::WHITE);
                painter.add(sheet);
            }
            Layer::Hidden => {}
        }
    }
}

/// A picture laid out on the preview's page: its rectangle before the turn, turned about its centre.
struct Placed<'a> {
    picture: &'a Picture,
    rect: Rect,
    turn: Rot2,
    opacity: f32,
}

impl Placed<'_> {
    /// The picture drawn over the page.
    fn mesh(&self) -> egui::Mesh {
        let mut mesh = egui::Mesh::with_texture(self.picture.tex.id());
        mesh.add_rect_with_uv(self.rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(self.opacity));
        mesh.rotate(self.turn, self.rect.center());
        mesh
    }
}

/// What a sheet render is for: the document version, whether Update takes its marks away and
/// whether the white backdrops go, the page and the scale (×1000) it is drawn at.
type GlassKey = (DocId, u64, bool, bool, usize, u32);
/// The pages a sheet is made from: a [`GlassKey`] without its page and scale.
type GlassVersion = (DocId, u64, bool, bool);

/// The page shown on a transparent sheet ([`pdfcraft_engine::Document::pages_on_glass`]), drawn
/// over a picture behind the page so the picture shows only where the page paints nothing. The
/// pages are made once per document version and Update choice; only the page shown is kept.
pub(super) struct Glass {
    pages: Option<(GlassVersion, Option<Arc<Mutex<UnmarkedPages>>>)>,
    renders: JobQueue<GlassKey, Result<egui::ColorImage, String>>,
    shown: Option<(GlassKey, egui::TextureHandle)>,
    failed: Option<GlassKey>,
}

impl Glass {
    pub(super) fn new(renders: JobQueue<GlassKey, Result<egui::ColorImage, String>>) -> Self {
        Self { pages: None, renders, shown: None, failed: None }
    }

    /// `page` of `doc` on the sheet at `scale` pixels a point, without its marks of `without`
    /// and, with `replace_backdrops`, its white backdrop: `None` while it renders, or when it
    /// can't be.
    pub(super) fn texture(
        &mut self,
        ctx: &egui::Context,
        doc: &pdfcraft_engine::Document,
        without: Option<MarkKind>,
        replace_backdrops: bool,
        page: usize,
        scale: f32,
    ) -> Option<egui::TextureId> {
        let version = (doc.id, doc.edit_generation(), without.is_some(), replace_backdrops);
        if self.pages.as_ref().map(|p| p.0) != Some(version) {
            self.renders.reprioritize(|_, _| None);
            self.shown = None;
            self.failed = None;
            self.pages = Some((version, doc.pages_on_glass(without, replace_backdrops).ok().map(|p| Arc::new(Mutex::new(p)))));
        }
        let want = (version.0, version.1, version.2, version.3, page, glass_scale(scale)?);
        while let Some(done) = self.renders.try_recv() {
            match done.result {
                Ok(image) if done.key == want => {
                    self.shown = Some((want, ctx.load_texture("marks-preview-glass", image, egui::TextureOptions::LINEAR)))
                }
                Err(_) if done.key == want => self.failed = Some(want),
                _ => {}
            }
        }
        if let Some((key, tex)) = &self.shown
            && *key == want
        {
            return Some(tex.id());
        }
        let pages = self.pages.as_ref()?.1.clone()?;
        if self.failed != Some(want) && !self.renders.contains(&want) {
            self.renders.reprioritize(|_, _| None);
            self.renders.submit(want, Priority::VISIBLE, move |cancel| {
                if cancel.is_cancelled() {
                    return Err("cancelled".to_string());
                }
                let mut pages = pages.lock().map_err(|_| "the pages are unavailable".to_string())?;
                let out = pages.render_page(page, scale).map_err(|e| e.to_string())?;
                Ok(crate::canvas::texture_image([out.width as usize, out.height as usize], out.rgba))
            });
        }
        #[cfg(target_arch = "wasm32")]
        self.renders.run_inline(1);
        None
    }
}

/// `scale` ×1000 for a [`GlassKey`], or `None` when it is not a positive, finite size a page
/// can be rendered at.
fn glass_scale(scale: f32) -> Option<u32> {
    (scale.is_finite() && scale > 0.0).then_some((scale * 1000.0) as u32).filter(|k| *k > 0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_sheet_is_rendered_only_at_a_positive_finite_scale() {
        assert_eq!(super::glass_scale(1.5), Some(1500));
        for bad in [0.0, -1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1e-6] {
            assert_eq!(super::glass_scale(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_page_row_takes_the_page_shape_within_the_room_the_dialog_has() {
        // A4 upright in a wide row: the page's height at that width, under the ceiling.
        assert_eq!(super::row_height(560.0, (595.0, 842.0), 420.0), 420.0);
        // Narrow, the same page is a shorter row: its own height at that width.
        assert!((super::row_height(200.0, (595.0, 842.0), 420.0) - 283.0).abs() < 1.0);
        // Wider than the ceiling allows, the row stops at the ceiling.
        assert_eq!(super::row_height(300.0, (595.0, 842.0), 420.0), 420.0);
        // A landscape page, 842 by 595, is the row that shape needs at that width.
        assert!((super::row_height(560.0, (842.0, 595.0), 420.0) - 395.7).abs() < 1.0);
        // A very wide page keeps the floor, so it is a page and not a strip.
        assert_eq!(super::row_height(560.0, (1600.0, 300.0), 420.0), 180.0);
        assert_eq!(super::row_height(0.0, (595.0, 842.0), 420.0), 180.0);
        // A size that is no size draws a page all the same.
        assert!(super::row_height(560.0, (0.0, 0.0), 420.0) > 0.0);
    }
}

/// The height the marks dialog gives its preview row: the page at its own shape in the width the row has,
/// bounded so the fields above it and the buttons below stay on the dialog, and a floor so even a wide page
/// is a page and not a strip.
pub(super) fn sheet_height(ui: &egui::Ui, size: (f64, f64)) -> f32 {
    let tallest = (ui.ctx().content_rect().height() * 0.4).clamp(200.0, 420.0);
    row_height(ui.available_width(), size, tallest)
}

/// The height of a row `width` wide that holds `size`'s page: the page's own shape, between a floor that keeps a
/// landscape page a page and a ceiling that keeps the rows above it and the buttons below it on the dialog.
fn row_height(width: f32, size: (f64, f64), tallest: f32) -> f32 {
    let (w, h) = (size.0.max(1.0) as f32, size.1.max(1.0) as f32);
    (width.max(0.0) * h / w).clamp(180.0_f32.min(tallest), tallest)
}

/// The page of the marks dialog's preview, drawn whole in a row `height` high: a white sheet the shape of the page, the
/// page's own picture over it where one is ready, then the marks and their guides.
///
/// The dialog draws this in a preview row of its own under the fields, as production does, rather than
/// leaving the page to the framework's preview: that one shows a small box between the fields, where a page
/// at 1:1 is a corner of the sheet, and only in a dialog that asks the framework for a preview at all.
pub(super) fn page_sheet(ui: &mut egui::Ui, height: f32, sheet: &super::marks_ui::PageSheet) {
    let (w, h) = (sheet.size.0.max(1.0) as f32, sheet.size.1.max(1.0) as f32);
    let width = ui.available_width().max(1.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height.max(1.0)), egui::Sense::hover());
    // The whole page in the row, its shape kept and its middle in the row's, as production draws its sample.
    let scale = (rect.width() / w).min(rect.height() / h);
    let page = Rect::from_center_size(rect.center(), vec2(w * scale, h * scale));
    draw_page(ui, page, rect, sheet);
}

/// The white sheet, the page's picture and the marks of a page laid out as `page`, of which only
/// what falls within `visible` is drawn.
fn draw_page(ui: &mut egui::Ui, page: Rect, visible: Rect, sheet: &super::marks_ui::PageSheet) {
    let painter = ui.painter().with_clip_rect(visible);
    painter.rect_filled(page, egui::CornerRadius::ZERO, Color32::WHITE);
    // The marks stay on the page, as they do in the pane the framework draws.
    let painter = painter.with_clip_rect(page.intersect(visible));
    let env = craft::ui::runtime::env::Env::of(ui);
    let content = craft::ui::primitives::ContentPainterCx::new(painter, &env, craft::ui::style::Ink::OnPanel);
    if let PreviewState::Ready(texture) = &sheet.state {
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        match sheet.tint {
            // The tint multiplies the mesh's colours, as the preview pane tints its own picture.
            Some(tint) => {
                let mut mesh = egui::Mesh::with_texture(texture.id);
                mesh.add_rect_with_uv(page, uv, tint.0);
                content.data_shapes([egui::Shape::mesh(mesh)]);
            }
            None => content.picture(texture.id, page, uv, 0.0),
        }
    }
    // The marks are placed from the page's rect, in the page's own points: the dialog's overlay reads the rect and
    // not the transform, which is the pane's view and has no view here.
    let view = CanvasTransform::new(1.0, Vec2::ZERO);
    (sheet.marks.as_ref())(&content, view, page);
}

/// Points of the page a header or footer strip shows beyond its margin.
const STRIP_CONTENT: f64 = 60.0;
/// The tallest a strip is drawn, so a narrow page doesn't push the buttons off the dialog.
const TALLEST_STRIP: f32 = 170.0;
/// The space between the top strip and the bottom one.
const STRIP_GAP: f32 = 10.0;
/// One tooth of a strip's torn edge: its width and depth.
const TOOTH: Vec2 = vec2(7.0, 4.0);

/// How many points of the page each of the header and footer's strips shows: the larger margin and
/// some of the page beside it, or all the lines typed if they need more; half the page at most.
pub(super) fn strip_points(hf: &pdfcraft_engine::HeaderFooter, page_height: f64) -> f64 {
    let (top, bottom) = hf.bands();
    let margin = hf.margins[0].max(hf.margins[1]);
    (margin + STRIP_CONTENT).max(top.max(bottom) + 12.0).min((page_height / 2.0).max(1.0))
}

/// The header and footer's preview, as Acrobat draws it: the top and the bottom of the page, each
/// `points` high and as wide as the dialog, torn off where the rest of the page is left out.
pub(super) fn strips_sheet(ui: &mut egui::Ui, sheet: &super::marks_ui::PageSheet, points: f64) {
    let (w, h) = (sheet.size.0.max(1.0) as f32, sheet.size.1.max(1.0) as f32);
    let points = (points as f32).clamp(1.0, h);
    let width = ui.available_width().max(1.0);
    let scale = (width / w).min(TALLEST_STRIP / points);
    let strip = vec2(w * scale, points * scale);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 2.0 * (strip.y + TOOTH.y) + STRIP_GAP), egui::Sense::hover());
    let left = rect.center().x - strip.x / 2.0;
    let top = Rect::from_min_size(pos2(left, rect.top()), strip);
    let bottom = Rect::from_min_size(pos2(left, rect.bottom() - strip.y), strip);
    let whole = vec2(strip.x, h * scale);
    // The same whole page both times, hung from the top strip's top and stood on the bottom one's bottom.
    draw_page(ui, Rect::from_min_size(top.min, whole), top, sheet);
    draw_page(ui, Rect::from_min_size(bottom.max - whole, whole), bottom, sheet);
    torn_outline(ui.painter(), top, true);
    torn_outline(ui.painter(), bottom, false);
}

/// The outline of a strip: straight on three sides, zigzag on the torn one (under the top strip,
/// over the bottom one).
fn torn_outline(painter: &egui::Painter, part: Rect, upper: bool) {
    let (torn, far, out) = if upper { (part.bottom(), part.top(), 1.0) } else { (part.top(), part.bottom(), -1.0) };
    let teeth = (part.width() / TOOTH.x).round().max(1.0) as u32;
    let step = part.width() / teeth as f32;
    let mut paper = egui::Mesh::default();
    let mut edge = vec![pos2(part.left(), torn)];
    for i in 0..teeth {
        let x = part.left() + i as f32 * step;
        let tip = pos2(x + step / 2.0, torn + out * TOOTH.y);
        let first = paper.vertices.len() as u32;
        for corner in [pos2(x, torn), tip, pos2(x + step, torn)] {
            paper.colored_vertex(corner, Color32::WHITE);
        }
        paper.add_triangle(first, first + 1, first + 2);
        edge.extend([tip, pos2(x + step, torn)]);
    }
    painter.add(paper);
    let ink = egui::Stroke::new(1.0, Color32::BLACK);
    painter.add(egui::Shape::line(edge, ink));
    let sides = vec![pos2(part.left(), torn), pos2(part.left(), far), pos2(part.right(), far), pos2(part.right(), torn)];
    painter.add(egui::Shape::line(sides, ink));
}
