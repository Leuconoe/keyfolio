use crate::{Category, Item, Store, home, i18n::tr, options};
use ab_glyph::{Font, FontRef, ScaleFont, point};
use eframe::egui::*;
use image::{ImageEncoder, Rgba, RgbaImage};
use rusqlite::{Transaction, params};

pub fn save(tx: &Transaction, id: i64, item: &Item) -> rusqlite::Result<()> {
    tx.execute("DELETE FROM gallery WHERE board=?", [id])?;
    for bytes in &item.gallery {
        tx.execute("INSERT INTO gallery VALUES (?,?)", params![id, bytes])?;
    }
    Ok(())
}
pub fn load(db: &Store, id: i64) -> rusqlite::Result<Vec<Vec<u8>>> {
    db.0.prepare("SELECT photo FROM gallery WHERE board=? ORDER BY rowid")?
        .query_map([id], |row| row.get(0))?
        .collect()
}

pub const LABELS: [&str; 10] = [
    "사진",
    "제조사",
    "배열",
    "하우징",
    "색상",
    "결합 방식",
    "보강판·튜닝",
    "키캡",
    "스위치",
    "액세서리",
];
pub type Options = [bool; 10];
// Keep the original ten slots so saved checkboxes still map to the same fields.
pub const COMPACT: Options = [
    true, false, false, false, false, true, true, true, true, false,
];

#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Signature {
    pub enabled: bool,
    pub nickname: String,
}

const WIDTH: u32 = 1200;
const LEFT: u32 = 34;
const COLUMN: u32 = 378;
const CELL: u32 = 350;
const TITLE: f32 = 21.;
const VALUE: f32 = 23.;
const LINE_HEIGHT: u32 = 26;

fn wrap(text: &str) -> Vec<String> {
    let font = FontRef::try_from_slice(include_bytes!("../assets/Pretendard-Medium.ttf")).unwrap();
    let fallback = crate::i18n::chinese_font().and_then(|data| FontRef::try_from_slice(data).ok());
    let mut width = 0.;
    let mut line = String::new();
    let mut result = Vec::new();
    for ch in text.trim().chars() {
        let current = if font.glyph_id(ch).0 == 0 {
            fallback.as_ref().unwrap_or(&font)
        } else {
            &font
        };
        let advance = current.as_scaled(VALUE).h_advance(current.glyph_id(ch));
        if width + advance > CELL as f32 || ch == '\n' {
            result.push(std::mem::take(&mut line));
            width = 0.;
        }
        if ch.is_control() || (line.is_empty() && ch.is_whitespace()) {
            continue;
        }
        line.push(ch);
        width += advance;
    }
    if !line.is_empty() {
        result.push(line);
    }
    result
}

fn label(img: &mut RgbaImage, text: &str, x: u32, y: u32, width: u32, size: f32, color: [u8; 3]) {
    let bytes: &[u8] = if size == TITLE {
        include_bytes!("../assets/Pretendard-ExtraBold.ttf")
    } else {
        include_bytes!("../assets/Pretendard-Medium.ttf")
    };
    let Ok(font) = FontRef::try_from_slice(bytes) else {
        return;
    };
    let fallback = crate::i18n::chinese_font().and_then(|data| FontRef::try_from_slice(data).ok());
    let mut pen = x as f32;
    for ch in text.chars() {
        let font = if font.glyph_id(ch).0 == 0 {
            fallback.as_ref().unwrap_or(&font)
        } else {
            &font
        }
        .as_scaled(size);
        let id = font.glyph_id(ch);
        let next = pen + font.h_advance(id);
        if next > (x + width) as f32 {
            break;
        }
        let glyph = id.with_scale_and_position(size, point(pen, y as f32 + font.ascent()));
        pen = next;
        if let Some(g) = font.outline_glyph(glyph) {
            let origin = g.px_bounds().min;
            g.draw(|dx, dy, a| {
                if let Some(pixel) = img.get_pixel_mut_checked(
                    (origin.x + dx as f32) as u32,
                    (origin.y + dy as f32) as u32,
                ) {
                    for (v, c) in pixel.0.iter_mut().zip(color) {
                        *v = (*v as f32 * (1. - a) + c as f32 * a) as u8;
                    }
                }
            });
        }
    }
}

// 공유 가능한 정보만 명시적으로 추출한다. 상세 화면이나 메모를 캡처하지 않는다.
fn build(item: &Item, items: &[Item], options: Options) -> crate::snapshot::Build {
    let selected = |n: usize, value: &String| {
        if options[n] {
            value.clone()
        } else {
            String::new()
        }
    };
    let mut data = crate::snapshot::Build {
        name: item.name.clone(),
        maker: selected(1, &item.maker),
        layout: selected(2, &item.spec),
        housing: selected(3, &item.variant),
        color: selected(4, &item.color),
        mount: selected(5, &item.mount),
        plate: selected(6, &item.plate),
        tuning: selected(6, &item.tuning),
        keycaps: selected(7, &item.keycaps),
        switch: selected(8, &item.switch_name),
        ..Default::default()
    };
    for part in items {
        let Some(id) = part.id else { continue };
        let count = match part.category {
            Category::Keycaps if options[7] && item.cap_links.contains(&id) => {
                data.keycaps.clear();
                1
            }
            Category::Switch if options[8] && item.mounted.contains_key(&id) => {
                data.switch.clear();
                item.mounted[&id]
            }
            Category::Accessory if options[9] && item.mounted.contains_key(&id) => {
                item.mounted[&id]
            }
            _ => continue,
        };
        data.parts.push((part.category, part.name.clone(), count));
    }
    data
}

fn rows(data: &crate::snapshot::Build) -> Vec<(&'static str, String)> {
    let parts = |category, fallback: &str| {
        let names = data
            .parts
            .iter()
            .filter(|(cat, _, _)| *cat == category)
            .map(|(cat, name, n)| {
                if *cat == Category::Keycaps {
                    name.clone()
                } else {
                    format!("{name} × {n}")
                }
            })
            .collect::<Vec<_>>();
        if names.is_empty() {
            fallback.to_owned()
        } else {
            names.join(" · ")
        }
    };
    [
        ("SWITCH", parts(Category::Switch, &data.switch)),
        ("PLATE", options::display(&data.plate, options::PLATES)),
        ("MOUNT", options::display(&data.mount, options::MOUNTS)),
        ("KEYCAP", parts(Category::Keycaps, &data.keycaps)),
        ("MAKER", data.maker.clone()),
        ("LAYOUT", data.layout.clone()),
        ("CASE", data.housing.clone()),
        ("COLOR", data.color.clone()),
        ("ACCESSORIES", parts(Category::Accessory, "")),
        ("TUNING", options::display(&data.tuning, options::TUNING)),
    ]
    .into_iter()
    .filter(|(_, v)| !v.trim().is_empty())
    .collect()
}

fn render(
    item: &Item,
    items: &[Item],
    options: Options,
    signature: &Signature,
    photo: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    let picture = if options[0] {
        photo
            .map(image::load_from_memory)
            .transpose()
            .map_err(|e| e.to_string())?
    } else {
        None
    };
    let mut data = build(item, items, options);
    let mut fields = rows(&data);
    fields.insert(0, ("BOARD", item.name.clone()));
    if signature.enabled && !signature.nickname.trim().is_empty() {
        let at = fields
            .iter()
            .position(|(key, _)| !matches!(*key, "BOARD" | "SWITCH" | "PLATE" | "MOUNT" | "KEYCAP"))
            .unwrap_or(fields.len());
        fields.insert(at, ("NICKNAME", signature.nickname.trim().to_owned()));
    }
    let cells: Vec<_> = fields.iter().map(|(k, v)| (*k, wrap(v))).collect();
    let heights: Vec<_> = cells
        .chunks(3)
        .map(|row| {
            let lines = row
                .iter()
                .map(|(_, lines)| lines.len())
                .max()
                .unwrap_or(1)
                .max(1);
            22 + lines as u32 * LINE_HEIGHT + 6
        })
        .collect();
    let footer = heights.iter().sum::<u32>() + 32;
    if footer > 3600 {
        return Err("공유할 항목을 줄여 주세요.".into());
    }
    // Preserve the full photo and its aspect ratio, including portraits.
    let picture = picture.map(|p| p.resize(WIDTH, 3600, image::imageops::FilterType::Lanczos3));
    let top = picture.as_ref().map_or(0, |p| p.height());
    let mut img = RgbaImage::from_pixel(WIDTH, top + footer, Rgba([250, 250, 249, 255]));
    if let Some(picture) = picture {
        image::imageops::overlay(
            &mut img,
            &picture,
            i64::from((WIDTH - picture.width()) / 2),
            0,
        );
    }
    let mut y = top + 20;
    for (row, height) in cells.chunks(3).zip(heights) {
        for (column, (key, lines)) in row.iter().enumerate() {
            let x = LEFT + COLUMN * column as u32;
            label(&mut img, key, x, y, CELL, TITLE, [54, 54, 54]);
            for (i, line) in lines.iter().enumerate() {
                label(
                    &mut img,
                    line,
                    x,
                    y + 22 + LINE_HEIGHT * i as u32,
                    CELL,
                    VALUE,
                    [20, 20, 20],
                );
            }
        }
        y += height;
    }
    data.photo_height = top;
    let mut buf = Vec::new();
    let mut encoder = image::codecs::png::PngEncoder::new(&mut buf);
    encoder
        .set_exif_metadata(data.exif()?)
        .map_err(|e| e.to_string())?;
    encoder
        .write_image(
            &img,
            img.width(),
            img.height(),
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|e| e.to_string())?;
    Ok(buf)
}

#[derive(Default)]
pub struct Snapshot {
    pub active: bool,
    preview: Option<(TextureHandle, Vec<u8>)>,
    message: String,
}
impl Snapshot {
    pub fn show(
        &mut self,
        ctx: &Context,
        item: &Item,
        items: &[Item],
        options: &mut Options,
        signature: &mut Signature,
        photo: Option<&[u8]>,
    ) {
        let modal = Modal::new(Id::unique("snapshot"))
            .frame(
                Frame::new()
                    .fill(Color32::WHITE)
                    .inner_margin(22)
                    .corner_radius(16),
            )
            .show(ctx, |ui| {
                ui.set_width(640.);
                ui.heading(tr("공유용 스냅샷"));
                let before = *options;
                let old_signature = signature.clone();
                ui.horizontal_wrapped(|ui| {
                    for (v, name) in options.iter_mut().zip(LABELS) {
                        ui.checkbox(v, tr(name));
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut signature.enabled, tr("공개 닉네임"));
                    if signature.enabled {
                        home::input(
                            ui,
                            TextEdit::singleline(&mut signature.nickname)
                                .desired_width(180.)
                                .char_limit(36)
                                .hint_text(tr("닉네임 입력")),
                        );
                    }
                    if ui.button(tr("기본 구성")).clicked() {
                        *options = COMPACT;
                    }
                });
                if self.preview.is_none() || before != *options || *signature != old_signature {
                    self.message.clear();
                    self.preview = None;
                    match render(item, items, *options, signature, photo).and_then(|bytes| {
                        Ok((
                            home::texture(ctx, "snapshot", &bytes).map_err(|e| e.to_string())?,
                            bytes,
                        ))
                    }) {
                        Ok(data) => self.preview = Some(data),
                        Err(e) => self.message = e,
                    }
                }
                if let Some((tex, bytes)) = &self.preview {
                    let size = tex.resolution_vec2();
                    ui.vertical_centered(|ui| {
                        ui.image((
                            tex.id(),
                            size * (625. / size.x)
                                .min((ctx.content_rect().height() - 332.).max(180.) / size.y),
                        ));
                    });
                    ui.horizontal(|ui| {
                        if ui.add(crate::editor::primary(tr("PNG 저장"))).clicked()
                            && let Some(path) = rfd::FileDialog::new()
                                .set_file_name("Keyfolio.png")
                                .add_filter("PNG", &["png"])
                                .save_file()
                        {
                            self.message = std::fs::write(path, bytes).map_or_else(
                                |e| e.to_string(),
                                |_| "이미지를 저장했습니다.".into(),
                            );
                        }
                        if ui.button(tr("이미지 복사")).clicked()
                            && let Ok(img) = image::load_from_memory(bytes)
                        {
                            let buf = img.into_rgba8();
                            ctx.copy_image(ColorImage::from_rgba_unmultiplied(
                                [buf.width() as usize, buf.height() as usize],
                                buf.as_raw(),
                            ));
                            self.message = "이미지를 복사했습니다.".into();
                        }
                    });
                }
                ui.label(tr(
                    "PNG에 선택한 사양을 EXIF로 저장합니다. 이미지 복사 시 EXIF는 제외됩니다.",
                ));
                ui.horizontal(|ui| {
                    if ui.button(tr("돌아가기")).clicked() {
                        self.active = false;
                        self.preview = None;
                    }
                    ui.label(tr(&self.message));
                });
            });
        if modal.should_close() {
            self.active = false;
            self.preview = None;
        }
    }
}
#[test]
fn private_fields_not_exported() {
    let mut item = Item::new(Category::Keyboard);
    item.name = "테스트".into();
    item.notes = "SECRET".into();
    item.location = "SECRET".into();
    item.seller = "SECRET".into();
    item.color = "보라색".into();
    assert_eq!(
        rows(&build(&item, &[], [true; 10])),
        vec![("COLOR", "보라색".into())]
    );
    assert!(rows(&build(&item, &[], [false; 10])).is_empty());
    assert!(render(&item, &[], [true; 10], &Signature::default(), None).is_ok());
}

#[test]
fn png_restores_only_selected_specs_and_installed_quantities() {
    let mut item = Item::new(Category::Keyboard);
    item.name = "Lavender 65".into();
    item.maker = "PRIVATE".into();
    item.switch_name = "PRIVATE".into();
    item.notes = "PRIVATE".into();
    item.plate = "PC".into();
    item.keycaps = "크림".into();
    item.mounted.insert(34, 67);
    item.mounted.insert(44, 1);
    let mut sw = Item::new(Category::Switch);
    sw.id = Some(34);
    sw.name = "리니어".into();
    sw.quantity = 90;
    sw.seller = "PRIVATE".into();
    let mut part = Item::new(Category::Accessory);
    part.id = Some(44);
    part.name = "PRIVATE".into();
    let signature = Signature {
        enabled: true,
        nickname: "PRIVATE".into(),
    };
    let bytes = render(
        &item,
        &[sw, part],
        COMPACT,
        &signature,
        Some(include_bytes!("../assets/hero.png")),
    )
    .unwrap();
    let plan = crate::snapshot::open(&bytes, &[]).unwrap();
    assert_eq!(plan.rows.len(), 2);
    assert!(!serde_json::to_string(&plan).unwrap().contains("PRIVATE"));
    let board = &plan.rows[1];
    assert_eq!(board.row.item.plate, "PC");
    assert_eq!(board.row.item.keycaps, "크림");
    assert_eq!(board.row.links, vec![(plan.rows[0].row.key.clone(), 67)]);
    let mut store = Store::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
    store.import_sheet(&plan, false).unwrap();
    let items = store.load().unwrap();
    let sw = items
        .iter()
        .find(|i| i.category == Category::Switch)
        .unwrap();
    assert_eq!(sw.quantity, 67);
    assert_eq!(sw.remaining(), 0);
    let cover = board.photo.as_ref().unwrap();
    assert_eq!(image::load_from_memory(cover).unwrap().height(), 800);
    assert!(crate::snapshot::open(cover, &[]).is_err());
    assert!(crate::snapshot::open(&bytes[..bytes.len() / 2], &[]).is_err());
    assert!(
        crate::snapshot::open(&bytes, &items)
            .unwrap()
            .rows
            .iter()
            .all(|e| e.skip)
    );
    let plain = render(&item, &[], [false; 10], &signature, None).unwrap();
    let single = crate::snapshot::open(&plain, &[]).unwrap();
    assert_eq!(single.rows.len(), 1);
    assert!(single.rows[0].photo.is_none());
    assert_eq!(single.rows[0].row.item.name, item.name);
    assert!(single.rows[0].row.item.plate.is_empty());
}

#[test]
fn snapshot_layout_and_opt_in_signature() {
    let mut item = Item::new(Category::Keyboard);
    item.name = "Lavender 75".into();
    item.switch_name = "저소음 리니어".into();
    item.keycaps = "크림 라벤더".into();
    item.plate = "PP".into();
    item.mount = "Top-mount".into();
    let mut signature = Signature {
        enabled: false,
        nickname: "Keyfolio".into(),
    };
    let unsigned = render(&item, &[], COMPACT, &signature, None).unwrap();
    assert_eq!(
        unsigned,
        render(&item, &[], COMPACT, &Signature::default(), None).unwrap()
    );
    signature.enabled = true;
    let signed = render(&item, &[], COMPACT, &signature, None).unwrap();
    assert_ne!(unsigned, signed);
    assert_eq!(image::load_from_memory(&signed).unwrap().height(), 140);
    let preview = render(
        &item,
        &[],
        COMPACT,
        &signature,
        Some(include_bytes!("../assets/hero.png")),
    )
    .unwrap();
    let img = image::load_from_memory(&preview).unwrap().into_rgba8();
    assert_eq!(img.dimensions(), (WIDTH, 940));
    for x in [LEFT, LEFT + COLUMN, LEFT + COLUMN * 2] {
        for y in [820, 874] {
            assert!((y..y + 45).any(|yy| (x..x + CELL).any(|xx| img.get_pixel(xx, yy)[0] < 100)));
        }
    }
    item.name = "긴 이름 테스트 ".repeat(12);
    let wrapped = render(&item, &[], COMPACT, &signature, None).unwrap();
    assert!(image::load_from_memory(&wrapped).unwrap().height() > 140);
}
