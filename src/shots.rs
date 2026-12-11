//! `--shots`: renders the window's pages into PNG files without opening a window.
//!
//! The pages are laid out exactly as on screen (same fonts, colors and 200 % scale) and are
//! then filled into an image pixel by pixel on the processor. So the result can be checked
//! without a graphics card, a window, or a look at the user's screen. A layout report says
//! for every page whether its contents fitted the card.

use std::collections::HashMap;
use std::path::Path;

use anyhow::Context;
use egui::epaint::{ClippedPrimitive, ColorImage, ImageData, Primitive, TextureId, Vertex};

use crate::{
    gui::{App, PAGE_NAMES, theme},
    state::{DeviceState, FanMode, KeyboardLight, OverheatAlarm, RingMode},
};

/// Pixels per point, as on this laptop (200 % scaling).
const SCALE: f32 = 2.0;
/// File names of the pages, in English so they are easy to type.
const FILE_NAMES: [&str; PAGE_COUNT] = [
    "status", "power", "charge", "fans", "lights", "ring", "service", "history",
];
const PAGE_COUNT: usize = 8;
/// Frames drawn before the image is filled: text boxes and scroll positions settle after the first.
const SETTLING_FRAMES: usize = 3;

/// One picture: a page, with the state it shows and whether the confirmation dialog is open.
struct Shot {
    name: &'static str,
    page: usize,
    state: DeviceState,
    dialog: bool,
    sleep_lighting: bool,
}

/// Renders every page into `folder` and writes the layout report next to the images.
pub fn render_all(folder: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(folder)
        .with_context(|| format!("не удалось создать папку {}", folder.display()))?;

    let mut shots: Vec<Shot> = FILE_NAMES
        .iter()
        .enumerate()
        .map(|(page, name)| Shot {
            name,
            page,
            state: sample_state(),
            dialog: false,
            sleep_lighting: false,
        })
        .collect();
    // The status page as it looks while the daemon is down, and the confirmation dialog.
    let mut offline = sample_state();
    offline.reachable = false;
    shots.push(Shot {
        name: "status-offline",
        page: 0,
        state: offline,
        dialog: false,
        sleep_lighting: false,
    });
    shots.push(Shot {
        name: "confirm",
        page: 3,
        state: sample_state(),
        dialog: true,
        sleep_lighting: false,
    });
    shots.push(Shot {
        name: "lights-sleep",
        page: 4,
        state: sample_state(),
        dialog: false,
        sleep_lighting: true,
    });

    let mut report = String::from("layout report in points (the window is drawn at 200 %)\n");
    let mut tree = String::from(
        "where every widget was drawn, in points (x and y from the top-left corner)\n",
    );
    let mut issues = 0;
    for (index, shot) in shots.iter().enumerate() {
        let (image, used, room, widgets) = render_page(shot);
        write_png(
            &folder.join(format!("{index:02}-{}.png", shot.name)),
            &image,
        )?;

        let (beyond_right, beyond_bottom) = (
            (used.right() - room.right()).max(0.0),
            (used.bottom() - room.bottom()).max(0.0),
        );
        // The dialog lies over the page on purpose, so only its own widgets are compared.
        let checked: Vec<theme::Drawn> = if shot.dialog {
            widgets
                .iter()
                .filter(|widget| widget.kind.starts_with('d'))
                .cloned()
                .collect()
        } else {
            widgets.clone()
        };
        let covered = overlaps(&checked);
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, theme::WINDOW_SIZE);
        let outside = checked
            .iter()
            .filter(|widget| !window.contains_rect(widget.rect))
            .count();
        let verdict = if beyond_right > 0.5 || beyond_bottom > 0.5 {
            issues += 1;
            "OVERFLOW"
        } else if !covered.is_empty() {
            issues += covered.len();
            "OVERLAP"
        } else if outside > 0 {
            issues += outside;
            "OUTSIDE"
        } else {
            "ok"
        };
        report.push_str(&format!(
            "{index:02} {:<17} {:<9} contents {}x{} (y {}..{}), room {}x{} (y {}..{}): beyond right {beyond_right:.0}, below {beyond_bottom:.0}, {} widgets checked\n",
            if shot.dialog { "Подтверждение" } else { PAGE_NAMES[shot.page] },
            verdict,
            used.width(),
            used.height(),
            used.top(),
            used.bottom(),
            room.width(),
            room.height(),
            room.top(),
            room.bottom(),
            checked.len(),
        ));
        for pair in &covered {
            report.push_str(&format!("   covers: {pair}\n"));
        }
        tree.push_str(&format!(
            "\npage {index:02} {}\n",
            if shot.dialog {
                "Подтверждение"
            } else {
                PAGE_NAMES[shot.page]
            }
        ));
        for widget in &widgets {
            // A "*" marks the button that shows the setting active now.
            let active = if widget.active && widget.kind == "button" {
                "* "
            } else {
                ""
            };
            let text = format!("{active}{}", widget.text.replace('\n', " / "));
            tree.push_str(&format!(
                "{:<8} x {:>6.1} y {:>6.1} w {:>6.1} h {:>5.1}  {text}\n",
                widget.kind,
                widget.rect.left(),
                widget.rect.top(),
                widget.rect.width(),
                widget.rect.height()
            ));
        }
    }

    report.insert_str(0, &format!("issues {issues}\n"));
    std::fs::write(folder.join("layout.txt"), &report)
        .with_context(|| "не удалось записать layout.txt".to_owned())?;
    std::fs::write(folder.join("tree.txt"), &tree)
        .with_context(|| "не удалось записать tree.txt".to_owned())?;
    let size = theme::WINDOW_SIZE * SCALE;
    std::fs::write(
        folder.join("done.txt"),
        format!(
            "pages {}\nimage {}x{} px at {} pixels per point\nrenderer: software (no graphics card)\nissues {issues}\n",
            shots.len(),
            size.x as u32,
            size.y as u32,
            SCALE
        ),
    )
    .with_context(|| "не удалось записать done.txt".to_owned())?;
    println!("issues {issues}");
    Ok(())
}

/// Pairs of drawn widgets that cover each other, which means the layout is broken there.
fn overlaps(widgets: &[theme::Drawn]) -> Vec<String> {
    let mut found = Vec::new();
    for (index, first) in widgets.iter().enumerate() {
        for second in &widgets[index + 1..] {
            let shared = first.rect.intersect(second.rect);
            if shared.width() > 0.5 && shared.height() > 0.5 {
                found.push(format!(
                    "{} {:?} and {} {:?}",
                    first.kind, first.text, second.kind, second.text
                ));
            }
        }
    }
    found
}

/// Draws one page a few times and fills its image. Also returns what the contents used, what the
/// card had room for, and where every widget lies.
fn render_page(shot: &Shot) -> (Image, egui::Rect, egui::Rect, Vec<theme::Drawn>) {
    let context = egui::Context::default();
    theme::install(&context);
    context.set_pixels_per_point(SCALE);
    let mut app = App::for_show(context.clone(), shot.state.clone());
    app.show_page(shot.page);
    if shot.name == "history" {
        app.seed_history_preview();
    }
    if shot.sleep_lighting {
        app.show_sleep_lighting_preview();
    }
    if shot.dialog {
        app.ask_for_show();
    }

    let input = || egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            theme::WINDOW_SIZE,
        )),
        ..Default::default()
    };
    let mut textures = Textures::default();
    let mut layout = None;
    let mut shapes = None;
    let mut widgets = Vec::new();
    for _ in 0..SETTLING_FRAMES {
        theme::start_tracing();
        let mut frame = context.run_ui(input(), |ui| layout = Some(app.draw(ui)));
        widgets = theme::finish_tracing();
        textures.update(&frame.textures_delta);
        // egui insists that its texture changes are acknowledged before they are dropped.
        frame.textures_delta.clear();
        shapes = Some(std::mem::take(&mut frame.shapes));
    }
    let (used, room) = layout.expect("every frame reports the layout");
    let primitives = context.tessellate(shapes.expect("a frame was drawn"), SCALE);
    let mut image = Image::new(theme::WINDOW_SIZE * SCALE);
    image.paint(&primitives, &textures);
    (image, used, room, widgets)
}

/// A plausible state of the laptop, so the pages show real-looking values.
pub(crate) fn sample_state() -> DeviceState {
    DeviceState {
        reachable: true,
        profile: Some("Silent".to_owned()),
        charge_full: false,
        charge_min: Some(55),
        charge_max: Some(60),
        battery_pct: Some(58),
        battery_state: Some("Разряжается".to_owned()),
        battery_health: Some("100.0 %".to_owned()),
        battery_cycles: Some(106),
        battery_voltage: Some("15.12 V".to_owned()),
        battery_energy: Some("46.35 Wh".to_owned()),
        cpu_temp: Some(47),
        system_temp: Some(34),
        cpu_rpm: Some(2447),
        gpu_rpm: Some(2764),
        fan_cpu: FanMode::Auto,
        fan_gpu: FanMode::Auto,
        keyboard: KeyboardLight::Low,
        ring: RingMode::Off,
        alarm: OverheatAlarm::At(95),
        telemetry: Some(false),
        service_version: Some("0.6.0".to_owned()),
        battery_power: Some("−11,7 Вт (−792 мА)".to_owned()),
        battery_remaining: Some("~1 ч 42 мин".to_owned()),
        battery_capacity: Some("3016 / 5200 мА·ч".to_owned()),
        ring_sleep: RingMode::Breath(Some("sleep")),
    }
}

/// Writes the image to a PNG file.
fn write_png(path: &Path, image: &Image) -> anyhow::Result<()> {
    let file = std::fs::File::create(path)
        .with_context(|| format!("не удалось создать файл {}", path.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), image.width, image.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(&image.pixels))
        .with_context(|| format!("не удалось записать PNG {}", path.display()))?;
    Ok(())
}

// ----- the images egui draws with -----

/// The images (the font atlas and any pictures) as egui handed them over.
#[derive(Default)]
struct Textures {
    images: HashMap<TextureId, Image>,
}

impl Textures {
    /// Applies what the last frame changed.
    fn update(&mut self, changes: &egui::TexturesDelta) {
        for (id, deltas) in &changes.set {
            for delta in deltas {
                let ImageData::Color(source) = &delta.image;
                match delta.pos {
                    // A whole new image.
                    None => {
                        self.images.insert(*id, Image::from_egui(source));
                    }
                    // A patch of an image that already exists.
                    Some([x, y]) => {
                        if let Some(target) = self.images.get_mut(id) {
                            target.paste(x, y, source);
                        }
                    }
                }
            }
        }
        for id in &changes.free {
            self.images.remove(id);
        }
    }

    /// The pixel at the texture position (`u`, `v`), both from 0 to 1 across the image, as
    /// premultiplied RGBA; white where there is no image and transparent outside of it.
    fn pixel(&self, id: &TextureId, u: f32, v: f32) -> [f32; 4] {
        let Some(image) = self.images.get(id) else {
            return [255.0; 4];
        };
        let (x, y) = (
            (u * image.width as f32).floor(),
            (v * image.height as f32).floor(),
        );
        let inside =
            (0.0..image.width as f32).contains(&x) && (0.0..image.height as f32).contains(&y);
        if !inside {
            return [0.0; 4];
        }
        let at = ((y as u32 * image.width + x as u32) * 4) as usize;
        image.pixels[at..at + 4]
            .iter()
            .map(|channel| f32::from(*channel))
            .collect::<Vec<_>>()
            .try_into()
            .expect("four channels per pixel")
    }
}

/// An RGBA image; the color is premultiplied with alpha, as in everything egui draws.
struct Image {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl Image {
    /// An image of `size` physical pixels, filled with the color the window is cleared with.
    fn new(size: egui::Vec2) -> Self {
        let (width, height) = (size.x as u32, size.y as u32);
        Self {
            width,
            height,
            pixels: theme::WINDOW.to_array().repeat((width * height) as usize),
        }
    }

    fn from_egui(source: &ColorImage) -> Self {
        Self {
            width: source.size[0] as u32,
            height: source.size[1] as u32,
            pixels: source
                .pixels
                .iter()
                .flat_map(|color| color.to_array())
                .collect(),
        }
    }

    /// Copies an image egui sent into this one, with its corner at (`x`, `y`).
    fn paste(&mut self, x: usize, y: usize, source: &ColorImage) {
        let [source_width, source_height] = source.size;
        for row in 0..source_height {
            let target_row = (y + row) as u32;
            if target_row >= self.height {
                break;
            }
            for column in 0..source_width {
                let target_column = (x + column) as u32;
                if target_column >= self.width {
                    break;
                }
                let at = ((target_row * self.width + target_column) * 4) as usize;
                self.pixels[at..at + 4]
                    .copy_from_slice(&source.pixels[row * source_width + column].to_array());
            }
        }
    }

    /// Fills the image with what egui prepared for a frame, the way a graphics card would:
    /// every triangle is covered pixel by pixel and blended over what is already there.
    fn paint(&mut self, primitives: &[ClippedPrimitive], textures: &Textures) {
        for primitive in primitives {
            let Primitive::Mesh(mesh) = &primitive.primitive else {
                continue;
            };
            let clip = primitive.clip_rect * SCALE;
            for triangle in mesh.indices.as_chunks::<3>().0 {
                self.triangle(
                    [
                        &mesh.vertices[triangle[0] as usize],
                        &mesh.vertices[triangle[1] as usize],
                        &mesh.vertices[triangle[2] as usize],
                    ],
                    mesh.texture_id,
                    textures,
                    clip,
                );
            }
        }
    }

    /// Blends one triangle into the image. A pixel counts when its center lies in the triangle.
    fn triangle(
        &mut self,
        corners: [&Vertex; 3],
        texture: TextureId,
        textures: &Textures,
        clip: egui::Rect,
    ) {
        let position = corners.map(|corner| corner.pos.to_vec2() * SCALE);
        let area = cross(position[1] - position[0], position[2] - position[0]);
        if area.abs() < 0.01 {
            return;
        }
        // Pixels whose center can lie in the triangle and in the clip rectangle.
        let (first, last) = (
            egui::Vec2::new(clip.left() - 0.5, clip.top() - 0.5),
            egui::Vec2::new(clip.right() - 0.5, clip.bottom() - 0.5),
        );
        let first = egui::Vec2::new(
            position
                .iter()
                .map(|p| p.x)
                .fold(f32::INFINITY, f32::min)
                .max(first.x)
                .ceil()
                .max(0.0),
            position
                .iter()
                .map(|p| p.y)
                .fold(f32::INFINITY, f32::min)
                .max(first.y)
                .ceil()
                .max(0.0),
        );
        let last = egui::Vec2::new(
            position
                .iter()
                .map(|p| p.x)
                .fold(f32::NEG_INFINITY, f32::max)
                .min(last.x)
                .ceil()
                .min(self.width as f32),
            position
                .iter()
                .map(|p| p.y)
                .fold(f32::NEG_INFINITY, f32::max)
                .min(last.y)
                .ceil()
                .min(self.height as f32),
        );
        let counterclockwise = area > 0.0;
        for y in first.y as i32..last.y as i32 {
            for x in first.x as i32..last.x as i32 {
                // The tiny offset decides pixels exactly on a shared edge the same way for
                // both triangles, so nothing is drawn twice or left out.
                let center = egui::vec2(x as f32 + 0.5 + 1.0e-4, y as f32 + 0.5 + 0.618e-4);
                let weight = [
                    cross(position[1] - center, position[2] - center),
                    cross(position[2] - center, position[0] - center),
                    cross(position[0] - center, position[1] - center),
                ];
                let inside = if counterclockwise {
                    weight.iter().all(|w| *w >= 0.0)
                } else {
                    weight.iter().all(|w| *w <= 0.0)
                };
                if !inside {
                    continue;
                }
                let weight = weight.map(|w| w / area.abs());
                let uv = corners[0].uv.to_vec2() * weight[0]
                    + corners[1].uv.to_vec2() * weight[1]
                    + corners[2].uv.to_vec2() * weight[2];
                let texel = textures.pixel(&texture, uv.x, uv.y);
                let tint = std::array::from_fn::<f32, 4, _>(|channel| {
                    corners
                        .iter()
                        .zip(weight)
                        .map(|(corner, w)| f32::from(corner.color.to_array()[channel]) * w)
                        .sum()
                });
                // Both the texel and the tint are premultiplied, and so is their product.
                let keep = 1.0 - texel[3] * tint[3] / (255.0 * 255.0);
                let at = ((y as u32 * self.width + x as u32) * 4) as usize;
                for channel in 0..4 {
                    let source = texel[channel] * tint[channel] / 255.0;
                    let there = f32::from(self.pixels[at + channel]);
                    self.pixels[at + channel] =
                        (source + there * keep).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
}

/// How far `b` lies to the left of `a`: positive when turning from `a` to `b` is counterclockwise.
fn cross(a: egui::Vec2, b: egui::Vec2) -> f32 {
    a.x * b.y - a.y * b.x
}
