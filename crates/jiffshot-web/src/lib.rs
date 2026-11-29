//! Jiffshot's image editor for the browser. The page (`www/`) owns the
//! window, input and file handling; this crate owns the document, renders it
//! with the same `jiffshot-doc` code as the desktop app, and hands back
//! straight-alpha RGBA rectangles for a 2D canvas, the selection overlay and
//! the properties panel's state as JSON.
//!
//! What the browser cannot do (screen and window capture of other apps,
//! video, the library, OCR-based smart tools, system fonts) is left out.

use jiffshot_doc::editor::{
    Cursor, Editor, Modifiers, Tool, EVENT_COLOR_PICKED, EVENT_FOCUS_TEXT, EVENT_RESIZED, TOOLS,
};
use jiffshot_doc::io::{self, Format};
use jiffshot_doc::object::{Cap, Dash};
use jiffshot_doc::{effects, text, Box2, Document, IRect, Pixmap, Pt, Rgba};
use serde_json::{json, Value};
use wasm_bindgen::prelude::*;

/// Pointer event kinds of [`WebEditor::pointer`].
pub const POINTER_DOWN: i32 = 0;
pub const POINTER_MOVE: i32 = 1;
pub const POINTER_UP: i32 = 2;

/// Modifier bits of [`WebEditor::pointer`].
pub const MOD_SHIFT: i32 = 1;
pub const MOD_CTRL: i32 = 2;
pub const MOD_ALT: i32 = 4;

/// Update flags: the panel should refresh, the canvas size changed (re-read
/// everything), a text box wants the text editor, the eyedropper picked a
/// color (see [`WebEditor::picked_color`]).
pub const FLAG_CHANGED: i32 = 1;
pub const FLAG_RESIZED: i32 = 2;
pub const FLAG_FOCUS_TEXT: i32 = 4;
pub const FLAG_COLOR_PICKED: i32 = 8;

/// Tools that need OCR or other desktop services, so the browser lacks them.
const UNSUPPORTED: &[Tool] = &[Tool::SmartMove, Tool::TextReplace];

/// The size of a new blank canvas.
const BLANK: (u32, u32) = (1280, 800);

#[wasm_bindgen(start)]
fn start() {
    // Panics show up in the browser console instead of as "unreachable".
    std::panic::set_hook(Box::new(|info| log(&info.to_string())));
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console, js_name = error)]
    fn log(message: &str);
}

/// Adds a TrueType or OpenType face used for every font family: the browser
/// gives pages no access to installed font files.
#[wasm_bindgen(js_name = registerFont)]
pub fn register_font(bold: bool, italic: bool, bytes: Vec<u8>) -> bool {
    text::register_font(bold, italic, bytes)
}

/// The editor and its document.
#[wasm_bindgen]
pub struct WebEditor {
    editor: Editor,
    /// The eyedropper's last color, until the page takes it.
    picked: Option<Rgba>,
}

impl Default for WebEditor {
    fn default() -> Self {
        Self::new()
    }
}

#[wasm_bindgen]
impl WebEditor {
    /// A blank white canvas.
    #[wasm_bindgen(constructor)]
    pub fn new() -> WebEditor {
        let mut editor = Editor::new(Document::blank(BLANK.0, BLANK.1, Rgba::WHITE));
        editor.set_tool(Tool::Arrow);
        WebEditor {
            editor,
            picked: None,
        }
    }

    /// Replaces the document with a blank canvas.
    #[wasm_bindgen(js_name = newBlank)]
    pub fn new_blank(&mut self, width: u32, height: u32) {
        self.editor.load(Document::blank(
            width.clamp(1, 16384),
            height.clamp(1, 16384),
            Rgba::WHITE,
        ));
    }

    /// Opens a Jiffshot document (`.jsd`) or an image (PNG, JPEG, BMP, GIF,
    /// WebP), replacing the current document.
    pub fn open(&mut self, bytes: Vec<u8>) -> Result<(), JsError> {
        self.try_open(bytes).map_err(js_error)
    }

    /// Opens straight-alpha RGBA pixels (a canvas `ImageData`), such as a
    /// frame from screen sharing.
    #[wasm_bindgen(js_name = openRgba)]
    pub fn open_rgba(&mut self, width: u32, height: u32, rgba: Vec<u8>) -> Result<(), JsError> {
        self.try_open_rgba(width, height, &rgba).map_err(js_error)
    }

    /// Adds an image file as an object over the document.
    #[wasm_bindgen(js_name = pasteImage)]
    pub fn paste_image(&mut self, bytes: Vec<u8>) -> Result<(), JsError> {
        let image = io::decode_image(&bytes).map_err(js_error)?;
        self.editor.set_tool(Tool::Select);
        self.editor.paste_image(image);
        Ok(())
    }

    pub fn width(&self) -> u32 {
        self.editor.document().width()
    }

    pub fn height(&self) -> u32 {
        self.editor.document().height()
    }

    #[wasm_bindgen(js_name = isModified)]
    pub fn is_modified(&self) -> bool {
        self.editor.is_modified()
    }

    // ---- input -------------------------------------------------------------

    /// Feeds one pointer event at (`x`, `y`) in document pixels; `tolerance`
    /// is the hit distance in document pixels. Returns
    /// `[x, y, w, h, flags, cursor]`: the display area to repaint, the
    /// `FLAG_*` bits and the cursor code for that point.
    pub fn pointer(&mut self, kind: i32, x: f64, y: f64, mods: i32, tolerance: f64) -> Vec<i32> {
        let p = Pt::new(x as f32, y as f32);
        let m = modifiers(mods);
        match kind {
            POINTER_DOWN => self.editor.pointer_down(p, m, tolerance as f32),
            POINTER_MOVE => self.editor.pointer_move(p, m),
            POINTER_UP => self.editor.pointer_up(p, m),
            _ => {}
        }
        let mut update = self.update();
        update[5] = self.editor.hover(p, tolerance as f32) as i32;
        update
    }

    /// The cursor code for the pointer resting at (`x`, `y`).
    pub fn hover(&self, x: f64, y: f64, tolerance: f64) -> i32 {
        self.editor
            .hover(Pt::new(x as f32, y as f32), tolerance as f32) as i32
    }

    /// Renders what changed since the last call (edits made from the panel)
    /// and reports it like [`pointer`](Self::pointer).
    pub fn flush(&mut self) -> Vec<i32> {
        self.update()
    }

    /// Straight-alpha RGBA of a display area, for `ImageData`.
    pub fn pixels(&self, x: i32, y: i32, w: i32, h: i32) -> Vec<u8> {
        area_rgba(self.editor.display(), IRect::new(x, y, w, h))
    }

    /// The color the eyedropper picked (`#RRGGBB`), once.
    #[wasm_bindgen(js_name = pickedColor)]
    pub fn picked_color(&mut self) -> Option<String> {
        self.picked.take().map(color_hex)
    }

    /// What to draw over the image, in document pixels, as JSON.
    pub fn overlay(&self) -> String {
        overlay_json(&self.editor).to_string()
    }

    // ---- tools and styles --------------------------------------------------

    /// The tools offered, in toolbar order, as a JSON list of names.
    pub fn tools(&self) -> String {
        let names: Vec<&str> = TOOLS
            .iter()
            .filter(|t| !UNSUPPORTED.contains(t))
            .map(|t| t.name())
            .collect();
        json!(names).to_string()
    }

    #[wasm_bindgen(js_name = setTool)]
    pub fn set_tool(&mut self, name: &str) -> bool {
        match Tool::from_name(name).filter(|t| !UNSUPPORTED.contains(t)) {
            Some(tool) => {
                self.editor.set_tool(tool);
                true
            }
            None => false,
        }
    }

    #[wasm_bindgen(js_name = setVariant)]
    pub fn set_variant(&mut self, value: &str) {
        self.editor.set_variant(value);
    }

    /// Sets the blur amount, zoom, dimming or tolerance of the selection, or
    /// of the current tool's new objects.
    #[wasm_bindgen(js_name = setAmount)]
    pub fn set_amount(&mut self, value: f32) {
        if self.editor.selected_amount().is_some() {
            self.editor.set_selected_amount(value);
        } else {
            let tool = self.editor.tool();
            self.editor.set_tool_amount(tool, value);
        }
    }

    /// Changes a style property of the selection and the current tool.
    /// Colors are `#RRGGBB` or `#AARRGGBB`; booleans `true`/`false`.
    #[wasm_bindgen(js_name = setStyle)]
    pub fn set_style(&mut self, property: &str, value: &str) -> Result<(), JsError> {
        self.try_set_style(property, value).map_err(js_error)
    }

    /// The tool, its variants, the style and the selection, as JSON.
    pub fn state(&self) -> String {
        state_json(&self.editor).to_string()
    }

    // ---- selection and history ---------------------------------------------

    #[wasm_bindgen(js_name = setSelectedText)]
    pub fn set_selected_text(&mut self, value: &str) {
        self.editor.set_selected_text(value);
    }

    /// Ends coalescing (after typing, say), so the next edit is its own undo
    /// step.
    pub fn seal(&mut self) {
        self.editor.seal();
    }

    pub fn deselect(&mut self) {
        self.editor.finish_polygon();
        self.editor.select(None);
    }

    #[wasm_bindgen(js_name = finishPolygon)]
    pub fn finish_polygon(&mut self) {
        self.editor.finish_polygon();
    }

    #[wasm_bindgen(js_name = selectAll)]
    pub fn select_all(&mut self) {
        self.editor.select_all();
    }

    #[wasm_bindgen(js_name = deleteSelected)]
    pub fn delete_selected(&mut self) -> bool {
        self.editor.delete_selected()
    }

    #[wasm_bindgen(js_name = duplicateSelected)]
    pub fn duplicate_selected(&mut self) -> bool {
        self.editor.duplicate_selected().is_some()
    }

    pub fn nudge(&mut self, dx: f32, dy: f32) {
        self.editor.nudge(dx, dy);
    }

    /// Brings the selection forward or back: 1 forward, 2 to the front,
    /// -1 backward, -2 to the back.
    pub fn arrange(&mut self, how: i32) {
        self.editor.arrange(how);
    }

    pub fn undo(&mut self) -> bool {
        self.editor.undo()
    }

    pub fn redo(&mut self) -> bool {
        self.editor.redo()
    }

    // ---- image commands ----------------------------------------------------

    /// Effect names for the Effects menu, as a JSON list.
    #[wasm_bindgen(js_name = effectNames)]
    pub fn effect_names(&self) -> String {
        let names: Vec<&str> = effects::catalog(Rgba::BLACK)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        json!(names).to_string()
    }

    /// Applies a whole-image effect as one undo step; border and color
    /// replacement use the current stroke and fill colors.
    #[wasm_bindgen(js_name = applyEffect)]
    pub fn apply_effect(&mut self, name: &str) -> Result<(), JsError> {
        self.try_apply_effect(name).map_err(js_error)
    }

    pub fn rotate(&mut self, clockwise: bool) {
        let label = if clockwise {
            "Rotate right"
        } else {
            "Rotate left"
        };
        self.editor.edit_document(label, |doc| {
            doc.rotate(clockwise);
            true
        });
    }

    pub fn flip(&mut self, horizontal: bool) {
        let label = if horizontal {
            "Flip horizontal"
        } else {
            "Flip vertical"
        };
        self.editor.edit_document(label, |doc| {
            doc.flip(horizontal);
            true
        });
    }

    /// Bakes every annotation into the image.
    pub fn flatten(&mut self) -> bool {
        self.editor.edit_document("Flatten", |doc| {
            if doc.objects.is_empty() {
                return false;
            }
            doc.flatten_objects();
            true
        })
    }

    /// Grows the canvas to show objects drawn past its edges.
    #[wasm_bindgen(js_name = expandToFit)]
    pub fn expand_to_fit(&mut self) -> bool {
        self.editor.expand_to_fit()
    }

    // ---- saving ------------------------------------------------------------

    /// The flattened image as `png`, `jpeg`, `webp`, `bmp`, `gif` or `pdf`.
    pub fn export(&self, format: &str, jpeg_quality: u8) -> Result<Vec<u8>, JsError> {
        self.try_export(format, jpeg_quality).map_err(js_error)
    }

    /// The editable document (`.jsd`), which the desktop app opens too.
    #[wasm_bindgen(js_name = saveDocument)]
    pub fn save_document(&mut self) -> Result<Vec<u8>, JsError> {
        self.try_save_document().map_err(js_error)
    }
}

/// The fallible commands with plain errors: `JsError` only exists in wasm,
/// and the tests run natively.
impl WebEditor {
    fn try_open(&mut self, bytes: Vec<u8>) -> Result<(), String> {
        let doc = open_bytes(bytes)?;
        self.editor.load(doc);
        Ok(())
    }

    fn try_open_rgba(&mut self, width: u32, height: u32, rgba: &[u8]) -> Result<(), String> {
        let pixmap = pixmap_from_rgba(width, height, rgba).ok_or("invalid image size")?;
        self.editor.load(Document::new(pixmap));
        self.editor.mark_unsaved();
        Ok(())
    }

    fn try_set_style(&mut self, property: &str, value: &str) -> Result<(), String> {
        let change = style_change(property, value)?;
        self.editor.update_style(property, change);
        Ok(())
    }

    fn try_apply_effect(&mut self, name: &str) -> Result<(), String> {
        let style = self.editor.current_style();
        let effect = effects::by_name_for(name, style.stroke, style.fill)
            .ok_or_else(|| format!("unknown effect: {name}"))?;
        if !self
            .editor
            .edit_document(name, |doc| effects::apply(doc, effect))
        {
            return Err(format!("could not apply {name}"));
        }
        Ok(())
    }

    fn try_export(&self, format: &str, jpeg_quality: u8) -> Result<Vec<u8>, String> {
        let format = format_of(format).ok_or_else(|| format!("unknown format: {format}"))?;
        io::encode(
            &self.editor.document().flatten(),
            format,
            jpeg_quality.clamp(1, 100),
        )
    }

    fn try_save_document(&mut self) -> Result<Vec<u8>, String> {
        let bytes = io::document_bytes(self.editor.document())?;
        self.editor.mark_saved();
        Ok(bytes)
    }

    /// Renders pending damage and reports it with the editor's new events.
    fn update(&mut self) -> Vec<i32> {
        let rect = self.editor.take_damage().unwrap_or_default();
        let events = self.editor.take_events();
        let mut flags = 0;
        if events != 0 {
            flags |= FLAG_CHANGED;
        }
        if events & EVENT_RESIZED != 0 {
            flags |= FLAG_RESIZED;
        }
        if events & EVENT_FOCUS_TEXT != 0 {
            flags |= FLAG_FOCUS_TEXT;
        }
        if events & EVENT_COLOR_PICKED != 0 {
            if let Some(color) = self.editor.picked_color() {
                self.picked = Some(color);
                flags |= FLAG_COLOR_PICKED;
            }
        }
        vec![
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            flags,
            Cursor::Default as i32,
        ]
    }
}

fn js_error(message: String) -> JsError {
    JsError::new(&message)
}

fn modifiers(bits: i32) -> Modifiers {
    Modifiers {
        shift: bits & MOD_SHIFT != 0,
        ctrl: bits & MOD_CTRL != 0,
        alt: bits & MOD_ALT != 0,
    }
}

/// A `.jsd` document (a zip archive) or an image file.
fn open_bytes(bytes: Vec<u8>) -> Result<Document, String> {
    if bytes.starts_with(b"PK\x03\x04") {
        io::document_from_bytes(bytes)
    } else {
        io::decode_image(&bytes).map(Document::new)
    }
}

fn format_of(name: &str) -> Option<Format> {
    Some(match name.to_ascii_lowercase().as_str() {
        "png" => Format::Png,
        "jpg" | "jpeg" => Format::Jpeg,
        "webp" => Format::Webp,
        "bmp" => Format::Bmp,
        "gif" => Format::Gif,
        "pdf" => Format::Pdf,
        _ => return None,
    })
}

fn pixmap_from_rgba(width: u32, height: u32, rgba: &[u8]) -> Option<Pixmap> {
    if rgba.len() != (width as usize) * (height as usize) * 4 {
        return None;
    }
    let mut pixmap = Pixmap::new(width, height)?;
    let (pixels, _) = rgba.as_chunks::<4>();
    for (dst, &[r, g, b, a]) in pixmap.pixels_mut().iter_mut().zip(pixels) {
        *dst = Rgba::new(r, g, b, a).premultiplied();
    }
    Some(pixmap)
}

/// The part of `area` inside `pm`, as straight-alpha RGBA rows.
fn area_rgba(pm: &Pixmap, area: IRect) -> Vec<u8> {
    let (pw, ph) = (pm.width() as i32, pm.height() as i32);
    let x0 = area.x.clamp(0, pw);
    let y0 = area.y.clamp(0, ph);
    let x1 = (area.x + area.w).clamp(x0, pw);
    let y1 = (area.y + area.h).clamp(y0, ph);
    let mut out = Vec::with_capacity(((x1 - x0) * (y1 - y0) * 4) as usize);
    let pixels = pm.pixels();
    for y in y0..y1 {
        let row = &pixels[(y * pw + x0) as usize..(y * pw + x1) as usize];
        for p in row {
            let c = p.demultiply();
            out.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
        }
    }
    out
}

fn box_json(b: &Box2) -> Value {
    json!([b.x0, b.y0, b.x1, b.y1])
}

fn overlay_json(editor: &Editor) -> Value {
    let mut selection = Value::Null;
    let mut rotation = 0.0;
    let mut handles = Vec::new();
    let mut canvas_handles = false;
    if let Some(b) = editor.selection_box() {
        selection = box_json(&b);
        rotation = editor
            .selected()
            .map_or(0.0, |s| if s.rotatable() { s.rotation } else { 0.0 });
        handles = editor.selection_handles();
    } else {
        let canvas = editor.canvas_handles();
        if !canvas.is_empty() {
            handles = canvas;
            canvas_handles = true;
        }
    }
    json!({
        "selection": selection,
        "rotation": rotation,
        "marquee": editor.marquee().map(|m| box_json(&m)),
        "boxSelect": editor.marquee_is_box_selection(),
        "handles": handles.iter().map(|(id, p)| json!([id, p.x, p.y])).collect::<Vec<_>>(),
        "canvasHandles": canvas_handles,
        "others": editor.other_boxes().iter().map(box_json).collect::<Vec<_>>(),
    })
}

fn color_hex(c: Rgba) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
}

fn cap_name(cap: Cap) -> &'static str {
    match cap {
        Cap::None => "None",
        Cap::Arrow => "Arrow",
        Cap::Dot => "Dot",
        Cap::OpenArrow => "Open arrow",
        Cap::Square => "Square",
        Cap::Diamond => "Diamond",
        Cap::Taper => "Taper",
    }
}

fn cap_of(name: &str) -> Option<Cap> {
    [
        Cap::None,
        Cap::Arrow,
        Cap::Dot,
        Cap::OpenArrow,
        Cap::Square,
        Cap::Diamond,
        Cap::Taper,
    ]
    .into_iter()
    .find(|c| cap_name(*c).eq_ignore_ascii_case(name))
}

fn state_json(editor: &Editor) -> Value {
    let tool = editor.tool();
    let style = editor.current_style();
    let selected = editor.selected();
    let amount = editor
        .selected_amount()
        .unwrap_or_else(|| editor.tool_amount(tool));
    json!({
        "tool": tool.name(),
        "variants": editor.variants_for(tool),
        "variant": editor.variant(tool),
        "amount": amount,
        "hasAmount": editor.selected_amount().is_some()
            || matches!(tool, Tool::Blur | Tool::Magnify | Tool::Spotlight | Tool::MagicWand | Tool::Fill | Tool::Pen),
        "style": {
            "stroke": color_hex(style.stroke),
            "strokeAlpha": style.stroke.a,
            "fill": color_hex(style.fill),
            "fillAlpha": style.fill.a,
            "textColor": color_hex(style.text_color),
            "width": style.width,
            "opacity": style.opacity,
            "fontSize": style.font_size,
            "bold": style.bold,
            "italic": style.italic,
            "shadow": style.shadow,
            "dash": format!("{:?}", style.dash),
            "startCap": cap_name(style.start_cap),
            "endCap": cap_name(style.end_cap),
        },
        "selection": selected.map(|o| json!({
            "id": o.id,
            "text": o.text(),
        })),
        "selectedCount": editor.selected_ids().len(),
        "undo": editor.undo_label(),
        "redo": editor.redo_label(),
        "modified": editor.is_modified(),
        "width": editor.document().width(),
        "height": editor.document().height(),
        "objects": editor.document().objects.len(),
    })
}

fn parse_color(value: &str) -> Result<Rgba, String> {
    Rgba::parse(value).ok_or_else(|| format!("not a color: {value}"))
}

fn parse_number(value: &str) -> Result<f32, String> {
    value
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("not a number: {value}"))
}

type StyleChange = Box<dyn Fn(&mut jiffshot_doc::object::Style)>;

/// The change setting `property` to `value` makes to a style.
fn style_change(property: &str, value: &str) -> Result<StyleChange, String> {
    let flag = value == "true";
    Ok(match property {
        "stroke" => {
            let c = parse_color(value)?;
            Box::new(move |s| s.stroke = c)
        }
        "fill" => {
            let c = parse_color(value)?;
            Box::new(move |s| s.fill = c)
        }
        "textColor" => {
            let c = parse_color(value)?;
            Box::new(move |s| s.text_color = c)
        }
        "width" => {
            let v = parse_number(value)?.clamp(0.0, 200.0);
            Box::new(move |s| s.width = v)
        }
        "opacity" => {
            let v = parse_number(value)?.clamp(0.05, 1.0);
            Box::new(move |s| s.opacity = v)
        }
        "fontSize" => {
            let v = parse_number(value)?.clamp(4.0, 400.0);
            Box::new(move |s| s.font_size = v)
        }
        "bold" => Box::new(move |s| s.bold = flag),
        "italic" => Box::new(move |s| s.italic = flag),
        "shadow" => Box::new(move |s| s.shadow = flag),
        "dash" => {
            let d = match value {
                "Solid" => Dash::Solid,
                "Dash" => Dash::Dash,
                "Dot" => Dash::Dot,
                _ => return Err(format!("unknown dash: {value}")),
            };
            Box::new(move |s| s.dash = d)
        }
        "startCap" => {
            let c = cap_of(value).ok_or_else(|| format!("unknown cap: {value}"))?;
            Box::new(move |s| s.start_cap = c)
        }
        "endCap" => {
            let c = cap_of(value).ok_or_else(|| format!("unknown cap: {value}"))?;
            Box::new(move |s| s.end_cap = c)
        }
        _ => return Err(format!("unknown style property: {property}")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drag(e: &mut WebEditor, from: (f64, f64), to: (f64, f64)) -> Vec<i32> {
        e.pointer(POINTER_DOWN, from.0, from.1, 0, 4.0);
        e.pointer(POINTER_MOVE, to.0, to.1, 0, 4.0);
        e.pointer(POINTER_UP, to.0, to.1, 0, 4.0)
    }

    #[test]
    fn drawing_an_arrow_damages_the_display_and_undoes() {
        let mut e = WebEditor::new();
        e.flush();
        assert!(e.set_tool("Arrow"));
        let update = drag(&mut e, (100.0, 100.0), (300.0, 200.0));
        assert!(
            update[2] > 0 && update[3] > 0,
            "arrow must damage the display"
        );
        assert_eq!(e.editor.document().objects.len(), 1);
        assert!(e.undo());
        assert!(e.editor.document().objects.is_empty());
    }

    #[test]
    fn pixels_are_straight_alpha_and_clipped() {
        let mut pm = Pixmap::new(2, 1).unwrap();
        pm.pixels_mut()[0] = Rgba::new(200, 100, 50, 128).premultiplied();
        let rgba = area_rgba(&pm, IRect::new(-5, -5, 100, 100));
        assert_eq!(rgba.len(), 8);
        assert_eq!(rgba[3], 128);
        assert!((rgba[0] as i32 - 200).abs() <= 2);
        assert_eq!(&rgba[4..], &[0, 0, 0, 0]);
    }

    #[test]
    fn images_and_documents_round_trip() {
        let mut e = WebEditor::new();
        e.new_blank(64, 48);
        e.set_tool("Shape");
        drag(&mut e, (5.0, 5.0), (40.0, 30.0));
        let png = e.try_export("png", 90).unwrap();
        let mut other = WebEditor::new();
        other.try_open(png).unwrap();
        assert_eq!((other.width(), other.height()), (64, 48));
        assert!(other.editor.document().objects.is_empty());

        let jsd = e.try_save_document().unwrap();
        other.try_open(jsd).unwrap();
        assert_eq!(other.editor.document().objects.len(), 1);
    }

    #[test]
    fn style_changes_apply_to_new_objects() {
        let mut e = WebEditor::new();
        e.set_tool("Line");
        e.try_set_style("stroke", "#00ff00").unwrap();
        e.try_set_style("width", "12").unwrap();
        assert!(e.try_set_style("width", "wide").is_err());
        assert!(e.try_set_style("nonsense", "1").is_err());
        let state: Value = serde_json::from_str(&e.state()).unwrap();
        assert_eq!(state["style"]["stroke"], "#00ff00");
        assert_eq!(state["style"]["width"], 12.0);
    }

    #[test]
    fn effects_are_listed_and_undoable() {
        let mut e = WebEditor::new();
        e.new_blank(80, 60);
        let names: Vec<String> = serde_json::from_str(&e.effect_names()).unwrap();
        assert!(names.iter().any(|n| n == "Border"));
        e.try_apply_effect("Border").unwrap();
        assert!(e.width() > 80);
        assert!(e.undo());
        assert_eq!(e.width(), 80);
        assert!(e.try_apply_effect("No such effect").is_err());
    }

    #[test]
    fn unsupported_tools_are_hidden() {
        let mut e = WebEditor::new();
        let tools: Vec<String> = serde_json::from_str(&e.tools()).unwrap();
        assert!(tools
            .iter()
            .all(|t| t != "Smart Move" && t != "Text Replace"));
        assert!(!e.set_tool("Smart Move"));
        assert!(e.set_tool("Text"));
    }

    #[test]
    fn rgba_frames_open_as_documents() {
        let mut e = WebEditor::new();
        assert!(e.try_open_rgba(2, 2, &[255; 16]).is_ok());
        assert_eq!((e.width(), e.height()), (2, 2));
        assert!(e.try_open_rgba(2, 2, &[255; 15]).is_err());
    }
}
