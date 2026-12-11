//! The dark look of the window: colors, fonts, the panels and the widgets every page shares.

use std::cell::{Cell, RefCell};
use std::sync::Arc;

use egui::{
    Color32, CornerRadius, FontFamily, FontId, Margin, RichText, Stroke, TextStyle, Ui, Vec2,
};

pub const WINDOW: Color32 = Color32::from_rgb(16, 20, 27);
pub const CARD: Color32 = Color32::from_rgb(22, 28, 37);
pub const CONTROL: Color32 = Color32::from_rgb(35, 44, 58);
pub const HOVER: Color32 = Color32::from_rgb(44, 57, 75);
pub const BORDER: Color32 = Color32::from_rgb(60, 74, 94);
pub const TEXT: Color32 = Color32::from_rgb(240, 245, 251);
pub const MUTED: Color32 = Color32::from_rgb(168, 183, 201);
pub const ACCENT: Color32 = Color32::from_rgb(149, 194, 255);
pub const GOOD: Color32 = Color32::from_rgb(110, 229, 174);
pub const BAD: Color32 = Color32::from_rgb(255, 143, 143);
pub const WARN: Color32 = Color32::from_rgb(255, 201, 117);
pub const PRESSED: Color32 = Color32::from_rgb(27, 62, 52);
pub const INPUT: Color32 = Color32::from_rgb(27, 35, 47);

/// The size the window opens with and cannot go below, in points.
pub const WINDOW_SIZE: Vec2 = Vec2::new(1004.0, 664.0);

/// Height of every button.
const BUTTON_HEIGHT: f32 = 34.0;

/// Name of the font family with the bold Windows font, for headings.
const BOLD: &str = "Segoe UI Bold";

/// Text in the bold family (falls back to the normal font when it is not installed).
pub fn bold(text: impl Into<String>) -> RichText {
    RichText::new(text).family(FontFamily::Name(BOLD.into()))
}

/// Puts the Windows fonts and the dark colors into the context.
pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(font_definitions());
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Small, FontId::proportional(12.0)),
            (TextStyle::Body, FontId::proportional(13.5)),
            (TextStyle::Button, FontId::proportional(13.5)),
            (TextStyle::Heading, FontId::proportional(17.0)),
            (TextStyle::Monospace, FontId::monospace(12.5)),
        ]
        .into();
        style.spacing.item_spacing = Vec2::new(8.0, 8.0);
        style.spacing.button_padding = Vec2::new(12.0, 6.0);

        let visuals = &mut style.visuals;
        visuals.override_text_color = Some(TEXT);
        visuals.panel_fill = WINDOW;
        visuals.window_fill = CARD;
        visuals.window_stroke = Stroke::new(1.0, BORDER);
        visuals.extreme_bg_color = INPUT;
        visuals.faint_bg_color = INPUT;
        visuals.hyperlink_color = ACCENT;
        visuals.error_fg_color = BAD;
        visuals.selection.bg_fill = ACCENT.gamma_multiply(0.35);
        visuals.selection.stroke = Stroke::new(1.0, ACCENT);

        let widgets = &mut visuals.widgets;
        for look in [
            &mut widgets.noninteractive,
            &mut widgets.inactive,
            &mut widgets.hovered,
            &mut widgets.active,
        ] {
            look.bg_stroke = Stroke::new(1.0, BORDER);
            look.corner_radius = CornerRadius::same(6);
            look.fg_stroke.color = TEXT;
        }
        widgets.noninteractive.bg_fill = CARD;
        widgets.noninteractive.weak_bg_fill = CARD;
        widgets.inactive.bg_fill = CONTROL;
        widgets.inactive.weak_bg_fill = CONTROL;
        widgets.hovered.bg_fill = HOVER;
        widgets.hovered.weak_bg_fill = HOVER;
        widgets.active.bg_fill = PRESSED;
        widgets.active.weak_bg_fill = PRESSED;
    });
}

/// Segoe UI for text, Consolas for output. When a font file is missing, egui's own fonts stay.
fn font_definitions() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    let regular = add_font(&mut fonts, "segoe-ui", r"C:\Windows\Fonts\segoeui.ttf");
    let heading = add_font(
        &mut fonts,
        "segoe-ui-bold",
        r"C:\Windows\Fonts\segoeuib.ttf",
    );
    let mono = add_font(&mut fonts, "consolas", r"C:\Windows\Fonts\consola.ttf");

    let proportional = fonts.families.entry(FontFamily::Proportional).or_default();
    if let Some(regular) = regular {
        proportional.insert(0, regular);
    }
    let mut bold_family = proportional.clone();
    if let Some(heading) = heading {
        bold_family.insert(0, heading);
    }
    fonts
        .families
        .insert(FontFamily::Name(BOLD.into()), bold_family);
    if let Some(mono) = mono {
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, mono);
    }
    fonts
}

/// Adds a font file under `name`; `None` when the file cannot be read.
fn add_font(fonts: &mut egui::FontDefinitions, name: &str, file: &str) -> Option<String> {
    let bytes = std::fs::read(file).ok()?;
    fonts
        .font_data
        .insert(name.to_owned(), Arc::new(egui::FontData::from_owned(bytes)));
    Some(name.to_owned())
}

/// The program's icon: a violet ring on the dark window color, with soft edges.
pub fn icon() -> egui::IconData {
    const SIZE: u32 = 64;
    let center = SIZE as f32 / 2.0 - 0.5;
    let [outer_r, outer_g, outer_b, _] = WINDOW.to_array();
    let [ring_r, ring_g, ring_b, _] = ACCENT.to_array();
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let distance = ((x as f32 - center).powi(2) + (y as f32 - center).powi(2)).sqrt();
            // Full on the ring (distance 22–29), fading out over 1.5 points on either side.
            let coverage = (1.0 - (distance - 25.5).abs() / 4.0).clamp(0.0, 1.0);
            let blend = |outer: u8, ring: u8| {
                (f32::from(outer) + (f32::from(ring) - f32::from(outer)) * coverage) as u8
            };
            let color = Color32::from_rgb(
                blend(outer_r, ring_r),
                blend(outer_g, ring_g),
                blend(outer_b, ring_b),
            );
            rgba.extend_from_slice(&color.to_array());
        }
    }
    egui::IconData {
        width: SIZE,
        height: SIZE,
        rgba,
    }
}

// ----- panels -----

/// The panel across the top with the live values.
pub fn header_panel(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    egui::Panel::top("header")
        .frame(
            egui::Frame::default()
                .fill(CARD)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(12)
                .inner_margin(Margin::symmetric(18, 12))
                .outer_margin(Margin::symmetric(16, 14)),
        )
        .show_separator_line(false)
        .show(ui, add_contents);
}

/// The column of page buttons on the left.
pub fn navigation_panel(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    egui::Panel::left("pages")
        .frame(
            egui::Frame::new()
                .fill(CARD)
                .corner_radius(12)
                .stroke(Stroke::new(1.0, BORDER))
                .inner_margin(10)
                .outer_margin(Margin {
                    left: 16,
                    right: 12,
                    top: 0,
                    bottom: 0,
                }),
        )
        .resizable(false)
        .exact_size(218.0)
        .show_separator_line(false)
        .show(ui, add_contents);
}

/// The status line at the bottom.
pub fn status_panel(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    egui::Panel::bottom("status")
        .frame(egui::Frame::NONE.inner_margin(Margin {
            left: 18,
            right: 16,
            top: 4,
            bottom: 8,
        }))
        .show_separator_line(false)
        .show(ui, add_contents);
}

/// Space between the edge of a page card and its contents, in points.
const PAGE_MARGIN: i8 = 18;

/// The card a page is drawn on. The page reports what its contents used; the card reports what
/// it had room for, so a caller can tell that something did not fit.
pub fn page_panel(
    ui: &mut Ui,
    add_contents: impl FnOnce(&mut Ui) -> egui::Rect,
) -> (egui::Rect, egui::Rect) {
    let panel = egui::CentralPanel::default()
        .frame(
            egui::Frame::default()
                .fill(CARD)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(12)
                .inner_margin(PAGE_MARGIN)
                .outer_margin(Margin {
                    left: 0,
                    right: 16,
                    top: 0,
                    bottom: 0,
                }),
        )
        .show(ui, add_contents);
    let room = panel
        .response
        .rect
        .shrink2(Vec2::splat(f32::from(PAGE_MARGIN)));
    (panel.inner, room)
}

// ----- the layout check: where the widgets were drawn -----

// Kept per thread: the window is drawn on one thread, and the tests draw several windows at once.
thread_local! {
    static TRACING: Cell<bool> = const { Cell::new(false) };
    static TRACE: RefCell<Vec<Drawn>> = const { RefCell::new(Vec::new()) };
}

/// A widget as it was drawn: what it is, what it says, whether it shows the setting that is
/// active now, and where it lies (in points).
#[derive(Debug, Clone)]
pub struct Drawn {
    pub kind: &'static str,
    pub text: String,
    /// For buttons: whether it is drawn as the setting that is active now (green).
    pub active: bool,
    pub rect: egui::Rect,
}

/// From now on, every widget made in this module notes where it was drawn.
pub fn start_tracing() {
    TRACE.with_borrow_mut(Vec::clear);
    TRACING.with(|tracing| tracing.set(true));
}

/// Stops noting and returns what was drawn since [`start_tracing`].
pub fn finish_tracing() -> Vec<Drawn> {
    TRACING.with(|tracing| tracing.set(false));
    TRACE.with_borrow(Clone::clone)
}

fn record(kind: &'static str, text: impl Into<String>, active: bool, rect: egui::Rect) {
    if !TRACING.with(Cell::get) {
        return;
    }
    let text: String = text.into().chars().take(70).collect();
    TRACE.with_borrow_mut(|trace| {
        trace.push(Drawn {
            kind,
            text,
            active,
            rect,
        })
    });
}

// ----- widgets -----

/// The open page has a blue highlight and a leading marker.
pub fn navigation_button(ui: &mut Ui, text: &str, open: bool) -> egui::Response {
    let caption = if open {
        format!("›  {text}")
    } else {
        format!("    {text}")
    };
    let button = egui::Button::new(RichText::new(caption).color(if open { ACCENT } else { TEXT }))
        .fill(if open { CONTROL } else { CARD })
        .stroke(if open {
            Stroke::new(1.0, BORDER)
        } else {
            Stroke::NONE
        })
        .min_size(Vec2::new(ui.available_width(), 30.0));
    let response = ui.add(button);
    focus_outline(ui, &response);
    record("nav", text, open, response.rect);
    response
}

/// A compact reading in the persistent header.
pub fn badge(ui: &mut Ui, text: &str) -> egui::Response {
    egui::Frame::new()
        .fill(INPUT)
        .corner_radius(8)
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| label(ui, text))
        .inner
}

/// A surface grouping controls for one task.
pub fn control_card(ui: &mut Ui, contents: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(INPUT)
        .corner_radius(9)
        .stroke(Stroke::new(1.0, BORDER))
        .inner_margin(12)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            contents(ui);
        });
}

/// A subpage selector. Its highlight indicates navigation, not a hardware setting.
pub fn tab(ui: &mut Ui, text: &str, selected: bool) -> egui::Response {
    let response = ui.add(
        egui::Button::new(RichText::new(text).color(if selected { ACCENT } else { TEXT }))
            .fill(if selected { CONTROL } else { CARD })
            .stroke(Stroke::new(1.0, if selected { ACCENT } else { BORDER }))
            .min_size(Vec2::new(0.0, BUTTON_HEIGHT)),
    );
    focus_outline(ui, &response);
    record("tab", text, selected, response.rect);
    response
}

/// A button of the page. A setting that is active now is drawn green.
pub fn choice(ui: &mut Ui, text: impl Into<String>, active: bool) -> egui::Response {
    sized_choice(ui, text, 0.0, active)
}

/// [`choice`] with a fixed width.
pub fn sized_choice(
    ui: &mut Ui,
    text: impl Into<String>,
    width: f32,
    active: bool,
) -> egui::Response {
    let text = text.into();
    let caption = if active {
        format!("● {text}")
    } else {
        text.clone()
    };
    let button = egui::Button::new(RichText::new(caption).color(if active { GOOD } else { TEXT }))
        .fill(if active { PRESSED } else { CONTROL })
        .stroke(Stroke::new(1.0, if active { GOOD } else { BORDER }))
        .min_size(Vec2::new(width, BUTTON_HEIGHT));
    let response = ui.add(button);
    focus_outline(ui, &response);
    record("button", text, active, response.rect);
    response
}

fn focus_outline(ui: &Ui, response: &egui::Response) {
    if response.has_focus() {
        ui.painter().rect_stroke(
            response.rect.expand(2.0),
            8,
            Stroke::new(2.0, ACCENT),
            egui::StrokeKind::Inside,
        );
    }
}

/// The question of the confirmation dialog.
pub fn question(ui: &mut Ui, text: &str) {
    let response = ui.add(egui::Label::new(text).wrap());
    record("dtext", text, false, response.rect);
}

/// One of the two equally wide buttons of the confirmation dialog.
pub fn dialog_choice(ui: &mut Ui, text: &str) -> egui::Response {
    let response = sized_choice(ui, text, 96.0, false);
    record("dbutton", text, false, response.rect);
    response
}

/// A line of text on a page.
pub fn label(ui: &mut Ui, text: impl Into<String>) -> egui::Response {
    label_colored(ui, text, TEXT)
}

/// A line of text on a page, in the given color.
pub fn label_colored(ui: &mut Ui, text: impl Into<String>, color: Color32) -> egui::Response {
    let text = text.into();
    let response = ui.add(egui::Label::new(RichText::new(text.clone()).color(color)));
    record("label", text, false, response.rect);
    response
}

/// A number the user types or drags, between the ends of `range`.
pub fn number(
    ui: &mut Ui,
    value: &mut i32,
    range: std::ops::RangeInclusive<i32>,
    suffix: &str,
) -> egui::Response {
    let response = ui.add(
        egui::DragValue::new(value)
            .range(range)
            .suffix(suffix)
            .max_decimals(0),
    );
    record("number", format!("{value}{suffix}"), false, response.rect);
    response
}

/// A drop-down list that shows `selected` while it is closed; `items` adds the entries.
pub fn combo<R>(
    ui: &mut Ui,
    id: &str,
    selected: impl Into<String>,
    items: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<Option<R>> {
    let selected = selected.into();
    let response = egui::ComboBox::from_id_salt(id)
        .selected_text(selected.clone())
        .show_ui(ui, items);
    record("combo", selected, false, response.response.rect);
    response
}

/// The title of a page.
pub fn title(ui: &mut Ui, text: &str) {
    let response = ui.add(egui::Label::new(bold(text).size(17.5).color(TEXT)).wrap());
    record("title", text, false, response.rect);
}

/// The name of a group of controls.
pub fn section(ui: &mut Ui, text: &str) {
    ui.add_space(2.0);
    let response = ui.add(egui::Label::new(bold(text).color(TEXT)).wrap());
    record("section", text, false, response.rect);
}

/// Explanatory text in a smaller, muted font.
pub fn note(ui: &mut Ui, text: &str) {
    ui.add_space(4.0);
    let response = ui.add(
        egui::Label::new(
            RichText::new(text)
                .color(MUTED)
                .text_style(TextStyle::Small),
        )
        .wrap(),
    );
    record("note", text, false, response.rect);
}

/// The value half of a row of a table: it wraps instead of being cut short.
pub fn value(ui: &mut Ui, text: impl Into<String>) {
    let text = text.into();
    let response = ui.add(egui::Label::new(RichText::new(text.clone()).color(TEXT)).wrap());
    record("value", text, false, response.rect);
}

/// Read-only text in the monospace font with scroll bars, as wide as there is room.
pub fn output_box(ui: &mut Ui, text: &mut String, rows: usize) {
    let response = ui.add(
        egui::TextEdit::multiline(text)
            .desired_width(ui.available_width())
            .desired_rows(rows)
            .font(TextStyle::Monospace)
            .interactive(false),
    );
    record("box", format!("{rows} rows"), false, response.rect);
}
