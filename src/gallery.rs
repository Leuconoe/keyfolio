use crate::{Category, Item, Store, home, i18n::tr, options};
use ab_glyph::{Font, FontRef, ScaleFont, point};
use eframe::egui::*;
use image::{Rgba, RgbaImage};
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

fn label(img: &mut RgbaImage, text: &str, x: u32, y: u32, width: u32, size: f32, color: [u8; 3]) {
    let bytes: &[u8] = if size > 35. {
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
fn rows(item: &Item, items: &[Item], options: Options) -> Vec<(&'static str, String)> {
    let parts = |cat| {
        items
            .iter()
            .filter(|t| t.category == cat)
            .filter_map(|t| {
                let id = t.id?;
                if item.cap_links.contains(&id) {
                    Some(t.name.clone())
                } else {
                    item.mounted.get(&id).map(|n| format!("{} × {n}", t.name))
                }
            })
            .collect::<Vec<_>>()
            .join(" · ")
    };
    let caps = parts(Category::Keycaps);
    let switches = parts(Category::Switch);
    let tuning = [
        options::display(&item.plate, options::PLATES),
        options::display(&item.tuning, options::TUNING),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");
    let values = [
        String::new(),
        item.maker.clone(),
        item.spec.clone(),
        item.variant.clone(),
        item.color.clone(),
        options::display(&item.mount, options::MOUNTS),
        tuning,
        if caps.is_empty() {
            item.keycaps.clone()
        } else {
            caps
        },
        if switches.is_empty() {
            item.switch_name.clone()
        } else {
            switches
        },
        parts(Category::Accessory),
    ];
    LABELS
        .into_iter()
        .zip(values)
        .zip(options)
        .filter_map(|((l, v), show)| (show && !v.is_empty()).then_some((l, v)))
        .collect()
}
fn render(
    item: &Item,
    items: &[Item],
    options: Options,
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
    let rows = rows(item, items, options);
    let lines: Vec<_> = rows
        .iter()
        .flat_map(|(k, v)| {
            v.chars()
                .collect::<Vec<_>>()
                .chunks(30)
                .enumerate()
                .map(|(n, s)| (if n == 0 { *k } else { "" }, s.iter().collect::<String>()))
                .collect::<Vec<_>>()
        })
        .collect();
    if lines.len() > 120 {
        return Err("공유할 항목을 줄여 주세요.".into());
    }
    let mut y = if picture.is_some() { 770 } else { 204 };
    let mut img = RgbaImage::from_pixel(
        1200,
        y + lines.len() as u32 * 55 + 60,
        Rgba([245, 242, 255, 255]),
    );
    label(
        &mut img,
        "KEYFOLIO    /    KEYBOARD COLLECTION",
        62,
        44,
        1050,
        28.,
        [103, 64, 219],
    );
    label(&mut img, &item.name, 58, 87, 1080, 67., [36, 26, 68]);
    if let Some(photo) = picture {
        let img2 = photo.thumbnail(1080, 540);
        image::imageops::overlay(
            &mut img,
            &img2,
            (1200 - img2.width() as i64) / 2,
            185 + (540 - img2.height() as i64) / 2,
        );
    }
    for (key, val) in lines {
        label(&mut img, tr(key), 62, y, 225, 29., [103, 64, 219]);
        label(&mut img, &val, 300, y, 860, 30., [35, 29, 62]);
        y += 55;
    }
    let mut buf = std::io::Cursor::new(Vec::new());
    img.write_to(&mut buf, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(buf.into_inner())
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
                ui.horizontal_wrapped(|ui| {
                    for (v, name) in options.iter_mut().zip(LABELS) {
                        ui.checkbox(v, tr(name));
                    }
                });
                if self.preview.is_none() || before != *options {
                    self.message.clear();
                    self.preview = None;
                    match render(item, items, *options, photo).and_then(|bytes| {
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
                                .min((ctx.content_rect().height() - 270.).max(180.) / size.y),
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
                        ui.label(tr("선택 항목은 다음에도 유지됩니다."));
                    });
                }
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
        rows(&item, &[], [true; 10]),
        vec![("색상", "보라색".into())]
    );
    assert!(rows(&item, &[], [false; 10]).is_empty());
    assert!(render(&item, &[], [true; 10], None).is_ok());
}
