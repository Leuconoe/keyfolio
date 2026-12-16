use crate::{Category, Item, Store, home, i18n::tr, options, sheet_plan::Preview, snapshot};
use eframe::egui::{self, Ui};
use std::io::Read;

#[derive(Default)]
pub struct Import {
    preview: Option<Preview>,
    cover: Option<egui::TextureHandle>,
    duplicates: bool,
    message: String,
}

impl Import {
    pub fn show(&mut self, ui: &mut Ui, items: &[Item], store: &mut Store) -> bool {
        ui.heading(tr("스냅샷 가져오기"));
        ui.label(tr(
            "Keyfolio에서 저장한 원본 PNG를 선택하세요. 미리보기는 내 컬렉션을 변경하지 않습니다.",
        ));
        if ui.button(tr("PNG 파일 선택")).clicked()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("PNG", &["png"])
                .pick_file()
        {
            *self = Self::default();
            let mut bytes = Vec::new();
            let result = std::fs::File::open(path)
                .and_then(|file| {
                    file.take(snapshot::MAX_SIZE as u64 + 1)
                        .read_to_end(&mut bytes)
                })
                .map_err(|_| "파일을 읽을 수 없습니다.".to_string())
                .and_then(|_| snapshot::open(&bytes, items));
            match result {
                Ok(plan) => {
                    self.cover = plan
                        .rows
                        .iter()
                        .find_map(|e| e.photo.as_deref())
                        .and_then(|bytes| home::texture(ui.ctx(), "snapshot-cover", bytes).ok());
                    self.preview = Some(plan);
                }
                Err(e) => self.message = e,
            }
        }
        if !self.message.is_empty() {
            ui.label(tr(&self.message));
        }
        let Some(plan) = &self.preview else {
            return false;
        };
        let Some(board) = plan
            .rows
            .iter()
            .find(|e| e.row.item.category == Category::Keyboard)
        else {
            return false;
        };
        let i = &board.row.item;
        ui.separator();
        ui.heading(format!("{} {}", i.maker, i.name).trim());
        if let Some(cover) = &self.cover {
            ui.add(
                egui::Image::new(cover)
                    .max_height(200.)
                    .max_width(ui.available_width()),
            );
        }
        for (label, value) in [
            ("배열", i.spec.as_str()),
            ("하우징", &i.variant),
            ("색상", &i.color),
            ("결합 방식", &options::display(&i.mount, options::MOUNTS)),
            (
                "폼 및 하우징 튜닝",
                &options::display(&i.tuning, options::TUNING),
            ),
            ("보강판", &options::display(&i.plate, options::PLATES)),
            ("키캡", &i.keycaps),
            ("스위치", &i.switch_name),
        ] {
            if !value.is_empty() {
                ui.label(format!("{}  {value}", tr(label)));
            }
        }
        for e in plan
            .rows
            .iter()
            .filter(|e| e.row.item.category != Category::Keyboard)
        {
            let part = &e.row.item;
            ui.label(format!(
                "{}  {} × {}",
                tr(part.category.label()),
                part.name,
                part.quantity
            ));
        }
        if board.skip {
            ui.checkbox(
                &mut self.duplicates,
                tr("중복 후보와 연결된 품목도 새로 추가"),
            );
        }
        if ui
            .add_enabled(
                !board.skip || self.duplicates,
                egui::Button::new(format!("{} ({})", tr("확인한 품목 추가"), plan.rows.len())),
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
