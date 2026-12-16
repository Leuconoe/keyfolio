use crate::{
    Category, Item, Store,
    i18n::tr,
    share_format::{self, INVALID, MAX, Record, TOO_BIG},
    sheet_plan::Preview,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use eframe::egui::{self, Ui};
use std::{
    fs,
    io::{Cursor, Read},
};

fn image(bytes: &[u8]) -> Result<image::DynamicImage, String> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| INVALID)?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    reader.decode().map_err(|_| INVALID.into())
}

fn export(items: &[Item], store: &Store) -> Result<String, String> {
    let mut rows = Vec::new();
    let mut total = 0;
    for i in items {
        let id = i.id.ok_or(INVALID)?;
        let photo = if let Some(bytes) = store.photo(id).map_err(|e| e.to_string())? {
            // 원본 사진의 메타데이터는 전달하지 않는다.
            let img = image(&bytes)?;
            let img = if img.width().max(img.height()) > 640 {
                img.thumbnail(640, 640)
            } else {
                img
            };
            let s = STANDARD.encode(crate::photo::encode(img)?);
            total += s.len();
            if total > MAX / 4 * 3 {
                return Err(TOO_BIG.into());
            }
            Some(s)
        } else {
            None
        };
        let links = if i.category == Category::Keyboard {
            i.mounted
                .iter()
                .map(|(&id, &n)| (id, n))
                .chain(i.cap_links.iter().map(|&id| (id, 1)))
                .collect()
        } else {
            vec![]
        };
        rows.push(Record {
            id,
            item: serde_json::to_value(i).map_err(|_| INVALID)?,
            links,
            photo,
        });
    }
    share_format::encode(rows)
}

fn open(text: &str, items: &[Item]) -> Result<Preview, String> {
    let plan = share_format::decode(text, items)?;
    for entry in &plan.rows {
        if let Some(bytes) = &entry.photo {
            image(bytes)?;
        }
    }
    Ok(plan)
}

#[derive(Default)]
pub struct Share {
    preview: Option<Preview>,
    message: String,
    duplicates: bool,
    selected: usize,
    cover: Option<(usize, egui::TextureHandle)>,
}

impl Share {
    fn read(&mut self, result: Result<String, String>, items: &[Item]) {
        *self = Self::default();
        match result.and_then(|text| open(&text, items)) {
            Ok(plan) => self.preview = Some(plan),
            Err(msg) => self.message = msg,
        }
    }

    pub fn show(&mut self, ui: &mut Ui, items: &[Item], store: &mut Store) -> bool {
        ui.heading(tr("컬렉션 공유"));
        ui.label(tr("품목, 기본 사양, 장착 관계와 대표 사진 한 장만 공유합니다. Base64는 암호화되지 않습니다."));
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Base64 복사")).clicked() {
                self.message = match export(items, store) {
                    Ok(code) => {
                        ui.ctx().copy_text(code);
                        "공유 코드를 복사했습니다.".into()
                    }
                    Err(e) => e,
                };
            }
            if ui.button(tr("파일 저장")).clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .set_file_name("Keyfolio-share.txt")
                    .add_filter("Base64", &["txt"])
                    .save_file()
            {
                self.message = match export(items, store)
                    .and_then(|code| fs::write(&path, code).map_err(|e| e.to_string()))
                {
                    Ok(()) => {
                        tr("저장 완료 · {path}").replace("{path}", &path.display().to_string())
                    }
                    Err(e) => e,
                };
            }
        });
        ui.separator();
        ui.heading(tr("공유 컬렉션 보기"));
        ui.label(tr("미리보기는 내 컬렉션을 변경하지 않습니다."));
        let paste = ui.button(tr("코드 붙여넣기")).clicked();
        if paste {
            self.read(
                arboard::Clipboard::new()
                    .and_then(|mut cb| cb.get_text())
                    .map_err(|_| INVALID.to_string()),
                items,
            );
        } else if let Some(text) = ui.input(|i| {
            i.events.iter().find_map(|e| {
                if let egui::Event::Paste(s) = e {
                    Some(s.clone())
                } else {
                    None
                }
            })
        }) {
            self.read(Ok(text), items);
        }
        if ui.button(tr("공유 파일 열기")).clicked()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("Keyfolio", &["txt", "b64", "png"])
                .pick_file()
        {
            *self = Self::default();
            let mut bytes = Vec::new();
            let result = fs::File::open(&path)
                .and_then(|f| f.take(MAX as u64 + 1).read_to_end(&mut bytes))
                .map_err(|_| INVALID.to_string())
                .and_then(|size| {
                    if size > MAX {
                        return Err(TOO_BIG.into());
                    }
                    if path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
                    {
                        crate::snapshot::open(&bytes, items)
                    } else {
                        open(std::str::from_utf8(&bytes).map_err(|_| INVALID)?, items)
                    }
                });
            match result {
                Ok(plan) => {
                    self.selected = plan
                        .rows
                        .iter()
                        .position(|r| r.row.item.category == Category::Keyboard)
                        .unwrap_or(0);
                    self.preview = Some(plan);
                }
                Err(e) => self.message = e,
            }
        }
        ui.label(tr(
            "Base64 텍스트 또는 Keyfolio 스냅샷 원본 PNG를 선택하세요.",
        ));
        if !self.message.is_empty() {
            ui.label(tr(&self.message));
        }
        let Some(plan) = &self.preview else {
            return false;
        };
        ui.separator();
        ui.columns(2, |cols| {
            egui::ScrollArea::vertical()
                .id_salt("shared-list")
                .max_height(280.)
                .show(&mut cols[0], |ui| {
                    for (index, e) in plan.rows.iter().enumerate() {
                        let i = &e.row.item;
                        let skip = if e.skip && !self.duplicates {
                            tr("제외")
                        } else {
                            ""
                        };
                        if ui
                            .selectable_label(
                                index == self.selected,
                                format!(
                                    "{skip} {} · {} {} × {}",
                                    tr(i.category.label()),
                                    i.maker,
                                    i.name,
                                    i.quantity
                                ),
                            )
                            .clicked()
                        {
                            self.selected = index;
                        }
                    }
                });
            let ui = &mut cols[1];
            let entry = &plan.rows[self.selected];
            let i = &entry.row.item;
            ui.strong(format!("{} {}", i.maker, i.name));
            if let Some(bytes) = &entry.photo {
                if self.cover.as_ref().map(|c| c.0) != Some(self.selected)
                    && let Ok(img) = image(bytes)
                {
                    let img = img.thumbnail(620, 320).into_rgba8();
                    let rgba = egui::ColorImage::from_rgba_unmultiplied(
                        [img.width() as usize, img.height() as usize],
                        img.as_raw(),
                    );
                    self.cover = Some((
                        self.selected,
                        ui.ctx()
                            .load_texture("share-cover", rgba, Default::default()),
                    ));
                }
                if let Some((_, cover)) = &self.cover {
                    ui.add(egui::Image::new(cover).max_height(150.));
                }
            }
            let (a, b) = i.category.fields();
            for (k, v) in [
                ("하위 카테고리", &i.subgroup),
                (a, &i.spec),
                (b, &i.variant),
                ("바닥압 (gf)", &i.bottom_out),
                ("색상", &i.color),
                ("결합 방식", &i.mount),
                ("폼 및 하우징 튜닝", &i.tuning),
                ("보강판", &i.plate),
                ("키캡", &i.keycaps),
                ("스위치", &i.switch_name),
            ] {
                if !v.is_empty() {
                    ui.label(format!("{}  {v}", tr(k)));
                }
            }
            if i.custom {
                ui.label(tr("커스텀 키보드"));
            }
            for (mode, on) in crate::model::MODES.iter().zip(i.modes) {
                if on {
                    ui.label(tr(mode));
                }
            }
            for (key, n) in &entry.row.links {
                if let Some(part) = plan.rows.iter().find(|p| p.row.key == *key) {
                    ui.label(format!("{} × {n}", part.row.item.name));
                }
            }
        });
        if plan.rows.iter().any(|e| e.skip) {
            ui.checkbox(
                &mut self.duplicates,
                tr("중복 후보와 연결된 품목도 새로 추가"),
            );
        }
        let count = plan
            .rows
            .iter()
            .filter(|e| !e.skip || self.duplicates)
            .count();
        if ui
            .add_enabled(
                count > 0,
                egui::Button::new(format!("{} ({count})", tr("확인한 품목 추가"))),
            )
            .clicked()
        {
            match store.import_sheet(plan, self.duplicates) {
                Ok(n) => {
                    *self = Self::default();
                    self.message = tr("{n}개 품목을 추가했습니다.").replace("{n}", &n.to_string());
                    return true;
                }
                Err(e) => self.message = e.to_string(),
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blank() -> Store {
        Store::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap()
    }

    #[test]
    fn only_public_data_and_one_cover_survive_sharing() {
        let mut source = blank();
        let mut sw = Item::new(Category::Switch);
        sw.name = "리니어".into();
        sw.quantity = 90;
        sw.variant = "35±2".into();
        sw.bottom_out = "45".into();
        sw.notes = "PRIVATE".into();
        sw.location = "PRIVATE".into();
        sw.seller = "PRIVATE".into();
        sw.price = Some(12345678);
        sw.disposal_currency = "USD".into();
        sw.purchase_date = "2025-08-01".into();
        sw.currency = "CNY".into();
        sw.extra.push(("PRIVATE".into(), "비고".into()));
        let png = |w| crate::photo::encode(image::DynamicImage::new_rgba8(w, 20)).unwrap();
        sw.gallery.push(png(10));
        let sid = source.save(&sw, Some(&png(800))).unwrap();
        let mut caps = Item::new(Category::Keycaps);
        caps.name = "PBT".into();
        let cid = source.save(&caps, None).unwrap();
        let mut board = Item::new(Category::Keyboard);
        board.name = "65%".into();
        board.modes = [true; 3];
        board.mounted.insert(sid, 67);
        board.cap_links.insert(cid);
        source.save(&board, None).unwrap();
        let mut private_sale = Item::new(Category::Artisan);
        private_sale.name = "키캡".into();
        private_sale.disposal_price = Some(78901234);
        private_sale.disposal_currency = "USD".into();
        source.save(&private_sale, None).unwrap();
        let text = export(&source.load().unwrap(), &source).unwrap();
        let raw = String::from_utf8(STANDARD.decode(&text).unwrap()).unwrap();
        for key in [
            "PRIVATE",
            "disposal",
            "location",
            "notes",
            "price",
            "seller",
            "currency",
            "purchase_date",
            "extra",
            "gallery",
            "history",
        ] {
            assert!(!raw.contains(key), "{key}");
        }
        let mut dest = blank();
        let mut existing = Item::new(Category::Artisan);
        existing.name = "기존".into();
        dest.save(&existing, None).unwrap();
        let plan = open(&format!("\n{text}\r\n"), &dest.load().unwrap()).unwrap();
        assert_eq!(dest.load().unwrap().len(), 1);
        assert_eq!(dest.import_sheet(&plan, false).unwrap(), 4);
        let items = dest.load().unwrap();
        assert!(items.iter().all(|i| !i.disposed()));
        let sw = items
            .iter()
            .find(|i| i.category == Category::Switch)
            .unwrap();
        let id = sw.id.unwrap();
        assert_ne!(id, sid);
        assert_eq!(sw.remaining(), 23);
        assert_eq!(sw.bottom_out, "45");
        assert!(sw.price.is_none() && sw.extra.is_empty());
        assert_eq!(
            image(&dest.photo(id).unwrap().unwrap()).unwrap().width(),
            640
        );
        assert!(crate::gallery::load(&dest, id).unwrap().is_empty());
        let board = items
            .iter()
            .find(|i| i.category == Category::Keyboard)
            .unwrap();
        assert_eq!(board.mounted[&id], 67);
        assert_eq!(board.cap_links.len(), 1);
        assert_eq!(board.modes, [true; 3]);
        let duplicates = open(&text, &items).unwrap();
        assert_eq!(dest.import_sheet(&duplicates, false).unwrap(), 0);
        assert_eq!(dest.load().unwrap(), items);
    }

    #[test]
    fn reject_bad_codes_and_strip_injected_private_fields() {
        let mut data = serde_json::json!({"format":"keyfolio.collection.v1","items":[
            {"id":10,"item":{"category":"Keyboard","name":"K","quantity":1,"notes":"private","price":100},"links":[[20,1]]},
            {"id":20,"item":{"category":"Switch","name":"S","quantity":1},"links":[]}
        ]});
        let read = |v: &serde_json::Value| open(&STANDARD.encode(v.to_string()), &[]);
        let plan = read(&data).unwrap();
        let board = &plan.rows[1].row.item;
        assert!(board.notes.is_empty() && board.price.is_none());
        assert!(open("?!", &[]).is_err());
        data["items"][0]["links"][0][1] = 2.into();
        assert!(read(&data).is_err());
        data["items"][0]["links"] = serde_json::json!([[30, 1]]);
        assert!(read(&data).is_err());
        data["items"][0]["links"] = serde_json::json!([]);
        data["items"][0]["photo"] = STANDARD.encode("bad").into();
        assert!(read(&data).is_err());
    }
}
