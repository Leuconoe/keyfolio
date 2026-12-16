use crate::{
    Category, Item, Store,
    i18n::tr,
    sheet_plan::{self, Preview},
};
use eframe::egui;
use std::{collections::HashMap, sync::mpsc};

const TEMPLATE: &[u8] = include_bytes!("../assets/Keyfolio-template.xlsx");

fn save_template(mut path: std::path::PathBuf) -> std::io::Result<std::path::PathBuf> {
    use std::io::Write;
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("xlsx"))
    {
        std::fs::write(&path, TEMPLATE)?;
    } else {
        // 대화상자에서 덮어쓰기를 확인한 경로와 달라지면 새 파일만 만든다.
        path.as_mut_os_string().push(".xlsx");
        std::fs::File::create_new(&path)?.write_all(TEMPLATE)?;
    }
    Ok(path)
}

#[test]
fn template_adds_xlsx_without_overwriting_an_unconfirmed_file() {
    let path = std::env::temp_dir().join(format!("keyfolio-form-{}", std::process::id()));
    let saved = save_template(path.clone()).unwrap();
    assert_eq!(saved, path.with_extension("xlsx"));
    assert_eq!(std::fs::read(&saved).unwrap(), TEMPLATE);
    assert_eq!(
        save_template(path).unwrap_err().kind(),
        std::io::ErrorKind::AlreadyExists
    );
    std::fs::remove_file(saved).unwrap();
}

#[test]
fn template_has_no_importable_examples_and_matches_import_columns() {
    use calamine::{Reader, Xlsx};
    let mut book = Xlsx::new(std::io::Cursor::new(TEMPLATE)).unwrap();
    let plan = crate::xlsx::parse(TEMPLATE).unwrap();
    assert!(plan.errors.is_empty(), "{:?}", plan.errors);
    assert!(plan.rows.is_empty());
    for (sheet, expected) in [
        (
            "소장품",
            "품목명|분류|ID|보유|하위 분류|제조사|구매일자|통화|총 구매가|구매처|보관 위치|메모|대표 사진",
        ),
        ("상세 사양", "ID|항목|값"),
        ("장착 내역", "키보드 ID|부품 ID|장착 수량"),
    ] {
        let range = book.worksheet_range(sheet).unwrap();
        let headers = range
            .rows()
            .next()
            .unwrap()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        assert_eq!(headers.join("|"), expected);
    }
}

impl Store {
    pub(crate) fn import_sheet(
        &mut self,
        preview: &Preview,
        duplicates: bool,
    ) -> Result<usize, Box<dyn std::error::Error>> {
        if !preview.errors.is_empty() {
            return Err("오류가 있는 파일은 등록할 수 없습니다.".into());
        }
        let tx = self.0.transaction()?;
        let mut mapping = HashMap::new();
        for entry in preview.rows.iter().filter(|e| duplicates || !e.skip) {
            let row = &entry.row;
            let mut item = row.item.clone();
            item.id = None;
            for (key, n) in &row.links {
                let &(id, category) = mapping
                    .get(key.as_str())
                    .ok_or("장착할 부품을 찾을 수 없습니다.")?;
                if category == Category::Keycaps {
                    item.cap_links.insert(id);
                } else {
                    item.mounted.insert(id, *n);
                }
            }
            let id = Store::save_item(&tx, &item, entry.photo.as_deref())
                .map_err(|e| format!("{} · {e}", row.source))?;
            if !row.history.is_empty() {
                // 새로 만든 키보드의 자동 기록 한 건을 파일의 원래 이력으로 대체한다.
                tx.execute("DELETE FROM build_history WHERE board=?", [id])?;
                for (date, summary) in row.history.iter().rev() {
                    tx.execute("INSERT INTO build_history(board,saved_at,summary) VALUES (?,datetime(?,'utc'),?)",rusqlite::params![id,date,summary])?;
                }
            }
            mapping.insert(row.key.as_str(), (id, item.category));
        }
        tx.commit()?;
        Ok(mapping.len())
    }
}

#[derive(Default)]
pub struct Import {
    reading: Option<mpsc::Receiver<Result<Preview, String>>>,
    preview: Option<Preview>,
    duplicates: bool,
    status: String,
}

impl Import {
    pub fn show(&mut self, ui: &mut egui::Ui, items: &[Item], store: &mut Store) -> bool {
        ui.heading(tr("Excel 가져오기"));
        ui.label(tr(
            "Keyfolio XLSX 또는 카테고리별 시트를 읽습니다. 기존 품목은 변경하지 않습니다.",
        ));
        let choose = ui
            .horizontal_wrapped(|ui| {
                let choose = ui
                    .add_enabled(
                        self.reading.is_none(),
                        egui::Button::new(tr("XLSX 파일 선택")),
                    )
                    .clicked();
                if ui.button(tr("엑셀 양식 다운로드")).clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .set_file_name("Keyfolio-template.xlsx")
                        .add_filter("Excel", &["xlsx"])
                        .save_file()
                {
                    self.status = match save_template(path) {
                        Ok(path) => {
                            tr("저장 완료 · {path}").replace("{path}", &path.display().to_string())
                        }
                        Err(e) => tr("저장 실패 · {error}").replace("{error}", &e.to_string()),
                    };
                }
                choose
            })
            .inner;
        if choose
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("Excel", &["xlsx"])
                .pick_file()
        {
            let (tx, rx) = mpsc::channel();
            *self = Self {
                reading: Some(rx),
                ..Self::default()
            };
            let ctx = ui.ctx().clone();
            let existing: Vec<_> = items.to_vec();
            std::thread::spawn(move || {
                let read = || {
                    let file = std::fs::File::open(path).map_err(|_| "파일을 열 수 없습니다.")?;
                    if file
                        .metadata()
                        .map_err(|_| "파일을 읽을 수 없습니다.")?
                        .len()
                        > sheet_plan::MAX_SIZE as u64
                    {
                        return Err("128 MiB 이하의 XLSX 파일을 선택해 주세요.".into());
                    }
                    let mut bytes = Vec::new();
                    use std::io::Read;
                    file.take(sheet_plan::MAX_SIZE as u64 + 1)
                        .read_to_end(&mut bytes)
                        .map_err(|_| "파일을 읽을 수 없습니다.")?;
                    sheet_plan::read(&bytes, &existing)
                };
                let _ = tx.send(read());
                ctx.request_repaint();
            });
        }
        if let Some(rx) = &self.reading {
            match rx.try_recv() {
                Ok(Ok(preview)) => self.preview = Some(preview),
                Ok(Err(error)) => self.status = error,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.status = "파일을 읽을 수 없습니다.".into()
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ui.spinner();
                    return false;
                }
            }
            self.reading = None;
        }
        if !self.status.is_empty() {
            ui.label(tr(&self.status));
        }
        let Some(preview) = &self.preview else {
            return false;
        };
        let skipped = preview.rows.iter().filter(|e| e.skip).count();
        if skipped > 0 {
            ui.checkbox(
                &mut self.duplicates,
                tr("중복 후보와 연결된 품목도 새로 추가"),
            );
        }
        let selected = preview.rows.iter().filter(|e| self.duplicates || !e.skip);
        let count = selected.clone().count();
        let photos = selected.filter(|e| e.photo.is_some()).count();
        ui.strong(
            tr("추가 {n}건 · 제외 {skip}건 · 대표 사진 {photos}장 · 오류 {errors}건")
                .replace("{n}", &count.to_string())
                .replace("{skip}", &(preview.rows.len() - count).to_string())
                .replace("{photos}", &photos.to_string())
                .replace("{errors}", &preview.errors.len().to_string()),
        );
        egui::ScrollArea::vertical()
            .id_salt("xlsx-preview")
            .max_height(180.)
            .show(ui, |ui| {
                for error in &preview.errors {
                    ui.colored_label(egui::Color32::DARK_RED, error);
                }
                for e in &preview.rows {
                    let i = &e.row.item;
                    let state = if e.skip && !self.duplicates {
                        tr("제외")
                    } else {
                        tr("품목 추가")
                    };
                    let price = i
                        .price
                        .map(|v| format!(" · {} {}", crate::model::money(v.into()), i.currency))
                        .unwrap_or_default();
                    ui.label(format!(
                        "{state} · {} · {} · {} {} × {}{price} {}",
                        e.row.source,
                        tr(i.category.label()),
                        i.maker,
                        i.name,
                        i.quantity,
                        i.purchase_date
                    ));
                }
            });
        let mut saved = false;
        let mut cancel = false;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    count > 0 && preview.errors.is_empty(),
                    egui::Button::new(tr("확인한 품목 추가")),
                )
                .clicked()
            {
                match store.import_sheet(preview, self.duplicates) {
                    Ok(n) => {
                        self.status =
                            tr("{n}개 품목을 추가했습니다.").replace("{n}", &n.to_string());
                        saved = true;
                    }
                    Err(e) => self.status = e.to_string(),
                }
            }
            cancel = ui.button(tr("취소")).clicked();
        });
        if saved || cancel {
            self.preview = None;
        }
        if cancel {
            self.status.clear();
        }
        saved
    }
}
