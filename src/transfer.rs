//! Local workbook export and explicit one-way publication of a public subset.
use crate::i18n::tr;
use crate::model::{Category, Item, MODES, money};
use crate::store::Store;
use eframe::egui::{self, Ui};
use reqwest::{Method, blocking::Client};
use rust_xlsxwriter::{Format, Workbook, Worksheet, XlsxError};
use serde_json::{Value, json};
use std::{collections::HashMap, path::Path, sync::mpsc, thread, time::Duration};

fn sheet<'a>(
    book: &'a mut Workbook,
    name: &str,
    columns: &[(&str, u16)],
) -> Result<&'a mut Worksheet, XlsxError> {
    let ws = book.add_worksheet();
    ws.set_name(name)?
        .set_freeze_panes(1, 1)?
        .set_row_height(0, 24)?;
    let header = Format::new()
        .set_background_color(0x493187)
        .set_font_color(0xFFFFFF)
        .set_bold();
    for (c, (title, width)) in columns.iter().enumerate() {
        ws.set_column_width(c as u16, *width)?
            .write_string_with_format(0, c as u16, *title, &header)?;
    }
    Ok(ws)
}

fn strings(ws: &mut Worksheet, row: u32, values: &[&str]) -> Result<(), XlsxError> {
    for (c, value) in values.iter().enumerate() {
        // Always write untrusted values literally, including leading '='.
        ws.write_string(row, c as u16, *value)?;
    }
    Ok(())
}

fn stock(item: &Item) -> (i64, i64) {
    let used = match item.category {
        Category::Keycaps => item.cap_links.len() as i64,
        _ => item.quantity - item.remaining(),
    };
    (used, item.quantity - used)
}

fn export(path: &Path, items: &[Item], store: &Store) -> Result<(), Box<dyn std::error::Error>> {
    let mut book = Workbook::new();
    let ws = sheet(
        &mut book,
        "소장품",
        &[
            ("ID", 11),
            ("품목명", 32),
            ("분류", 20),
            ("하위 분류", 22),
            ("제조사", 23),
            ("보유", 11),
            ("장착", 11),
            ("잔여", 11),
            ("통화", 11),
            ("총 구매가", 22),
            ("구매처", 26),
            ("보관 위치", 24),
            ("메모", 55),
            ("구매일자", 16),
            ("대표 사진", 20),
            ("처분 금액", 22),
            ("처분 통화", 12),
        ],
    )?;
    let date_format = Format::new().set_num_format("yyyy-mm-dd");
    for (idx, i) in items.iter().enumerate() {
        let row = idx as u32 + 1;
        if let Some(id) = i.id
            && let Some(bytes) = store.photo(id)?
        {
            let image = match rust_xlsxwriter::Image::new_from_buffer(&bytes) {
                Ok(image) => image,
                Err(_) => {
                    let png = crate::photo::encode(image::load_from_memory(&bytes)?)?;
                    rust_xlsxwriter::Image::new_from_buffer(&png)?
                }
            }
            .set_scale_to_size(116, 76, true);
            ws.set_row_height_pixels(row, 84)?
                .insert_image_with_offset(row, 14, &image, 4, 4)?;
        }
        let id = i.id.unwrap_or_default().to_string();
        strings(
            ws,
            row,
            &[&id, &i.name, i.category.label(), &i.subgroup, &i.maker],
        )?;
        ws.write_number(row, 5, i.quantity as f64)?;
        if matches!(
            i.category,
            Category::Switch | Category::Accessory | Category::Keycaps
        ) {
            let (used, free) = stock(i);
            ws.write_number(row, 6, used as f64)?
                .write_number(row, 7, free as f64)?;
        }
        ws.write_string(row, 8, &i.currency)?;
        if i.disposed() {
            ws.write_string(row, 16, i.disposal_code())?;
        }
        for (column, value) in [(9, i.price), (15, i.disposal_price)] {
            let Some(n) = value else { continue };
            if n > 999_999_999_999_999 {
                ws.write_string(row, column, money(n.into()))?;
            } else {
                let places = money(n.into())
                    .split_once('.')
                    .map_or(0, |(_, frac)| frac.len());
                let fmt = ["#,##0", "#,##0.0", "#,##0.00", "#,##0.000", "#,##0.0000"][places];
                ws.write_number_with_format(
                    row,
                    column,
                    n as f64 / 10000.,
                    &Format::new().set_num_format(fmt),
                )?;
            }
        }
        ws.write_string(row, 10, &i.seller)?
            .write_string(row, 11, &i.location)?
            .write_string(row, 12, &i.notes)?;
        if !i.purchase_date.is_empty() {
            if let Ok(date) = rust_xlsxwriter::ExcelDateTime::parse_from_str(&i.purchase_date) {
                ws.write_datetime_with_format(row, 13, date, &date_format)?;
            } else {
                ws.write_string(row, 13, &i.purchase_date)?;
            }
        }
    }
    ws.autofilter(0, 0, (items.len() as u32).max(1), 16)?;
    let details = sheet(
        &mut book,
        "상세 사양",
        &[("ID", 11), ("품목명", 32), ("항목", 24), ("값", 65)],
    )?;
    let mut row = 1;
    for i in items {
        let id = i.id.unwrap_or_default().to_string();
        let (a, b) = i.category.fields();
        let modes = MODES
            .iter()
            .zip(i.modes)
            .filter_map(|(name, on)| on.then_some(*name))
            .collect::<Vec<_>>()
            .join(", ");
        let fields = [
            (a, i.spec.as_str()),
            (b, &i.variant),
            ("커스텀", if i.custom { "예" } else { "아니요" }),
            ("연결 모드", &modes),
            ("색상", &i.color),
            ("바닥압 (gf)", &i.bottom_out),
            ("결합 방식", &i.mount),
            ("폼 및 하우징 튜닝", &i.tuning),
            ("보강판", &i.plate),
            ("키캡 직접 입력", &i.keycaps),
            ("스위치 직접 입력", &i.switch_name),
        ];
        for (key, value) in fields
            .into_iter()
            .chain(i.extra.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        {
            if !value.is_empty() {
                strings(details, row, &[&id, &i.name, key, value])?;
                row += 1;
            }
        }
    }
    details.autofilter(0, 0, (row - 1).max(1), 3)?;
    let links = sheet(
        &mut book,
        "장착 내역",
        &[
            ("키보드 ID", 15),
            ("키보드", 32),
            ("부품 ID", 15),
            ("분류", 20),
            ("부품명", 32),
            ("장착 수량", 15),
        ],
    )?;
    let lookup: HashMap<_, _> = items
        .iter()
        .filter_map(|i| i.id.map(|id| (id, i)))
        .collect();
    let boards = items.iter().filter(|i| i.category == Category::Keyboard);
    row = 1;
    for i in boards.clone() {
        for (&other, n) in i
            .mounted
            .iter()
            .map(|(k, v)| (k, *v))
            .chain(i.cap_links.iter().map(|id| (id, 1)))
        {
            let part = lookup
                .get(&other)
                .ok_or("연결된 부품을 찾을 수 없습니다.")?;
            strings(
                links,
                row,
                &[
                    &i.id.unwrap_or_default().to_string(),
                    &i.name,
                    &other.to_string(),
                    part.category.label(),
                    &part.name,
                ],
            )?;
            links.write_number(row, 5, n as f64)?;
            row += 1;
        }
    }
    links.autofilter(0, 0, (row - 1).max(1), 5)?;
    let history = sheet(
        &mut book,
        "빌드 이력",
        &[
            ("키보드 ID", 15),
            ("현재 품목명", 32),
            ("저장 일시 (현지)", 27),
            ("당시 구성", 110),
        ],
    )?;
    row = 1;
    let wrap = Format::new().set_text_wrap();
    for i in boards {
        let id = i.id.unwrap_or_default();
        for (date, summary) in store.history(id)? {
            strings(history, row, &[&id.to_string(), &i.name, &date])?;
            history.write_string_with_format(row, 3, summary, &wrap)?;
            row += 1;
        }
    }
    history.autofilter(0, 0, (row - 1).max(1), 3)?;
    book.save(path)?;
    Ok(())
}

const KEY: &str = "Keyfolio ID";
const OPTIONAL: [(&str, &str); 5] = [
    ("분류", "rich_text"),
    ("제조사", "rich_text"),
    ("보유", "number"),
    ("장착", "number"),
    ("잔여", "number"),
];

fn notion_id(value: &str) -> Result<String, String> {
    let raw = value
        .trim()
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("");
    let compact = raw.replace('-', "");
    let id = compact
        .get(compact.len().saturating_sub(32)..)
        .unwrap_or("");
    if id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(id.to_string())
    } else {
        Err("Notion 데이터베이스의 전체 주소 또는 ID를 입력하세요.".into())
    }
}

struct Api {
    token: String,
    client: Client,
}
impl Api {
    fn call(&self, method: Method, path: &str, body: Option<Value>) -> Result<Value, String> {
        thread::sleep(Duration::from_millis(350));
        let mut request = self
            .client
            .request(method, format!("https://api.notion.com/v1/{path}"))
            .header("Notion-Version", "2026-03-11")
            .bearer_auth(&self.token);
        if let Some(value) = body {
            request = request.json(&value);
        }
        let response = request
            .send()
            .map_err(|_| "Notion 연결 실패. 네트워크와 토큰을 확인하세요.")?;
        let status = response.status();
        if !status.is_success() {
            let msg = match status.as_u16() {
                401 => "내부 연결 토큰을 확인하세요.",
                403 | 404 => "데이터베이스 주소, 연결 공유 및 권한을 확인하세요.",
                429 => "요청이 많습니다. 잠시 후 다시 확인하세요.",
                _ => "데이터베이스 열 설정을 확인하세요.",
            };
            return Err(format!("Notion HTTP {status} · {msg}"));
        }
        response
            .json()
            .map_err(|_| "Notion 응답을 읽지 못했습니다.".into())
    }
}

#[derive(Clone, PartialEq)]
struct Entry {
    id: String,
    name: String,
    category: &'static str,
    maker: String,
    quantity: i64,
    stock: Option<(i64, i64)>,
}
fn entries(items: &[Item], prefix: &str) -> Vec<Entry> {
    items
        .iter()
        .filter_map(|i| {
            Some(Entry {
                id: format!("{prefix}{}", i.id?),
                name: i.name.clone(),
                category: i.category.label(),
                maker: i.maker.clone(),
                quantity: i.quantity,
                stock: matches!(
                    i.category,
                    Category::Switch | Category::Accessory | Category::Keycaps
                )
                .then(|| stock(i)),
            })
        })
        .collect()
}
struct Plan {
    source: String,
    title: String,
    columns: Vec<&'static str>,
    existing: HashMap<String, String>,
    entries: Vec<Entry>,
}
impl Plan {
    fn payload(&self, e: &Entry) -> Value {
        let text = |s: &str| json!({"rich_text":[{"text":{"content":s}}]});
        let mut props = json!({(self.title.as_str()):{"title":[{"text":{"content":e.name}}]},(KEY):text(&e.id)});
        for &name in &self.columns {
            props[name] = match name {
                "분류" => text(e.category),
                "제조사" if e.maker.is_empty() => json!({"rich_text":[]}),
                "제조사" => text(&e.maker),
                "보유" => json!({"number":e.quantity}),
                "장착" => json!({"number":e.stock.map(|x|x.0)}),
                _ => json!({"number":e.stock.map(|x|x.1)}),
            };
        }
        json!({"properties":props})
    }
}

fn collect(api: &Api, db: &str, records: Vec<Entry>, prefix: &str) -> Result<Plan, String> {
    let database = api.call(Method::GET, &format!("databases/{db}"), None)?;
    let sources = database["data_sources"]
        .as_array()
        .ok_or("데이터 원본이 없습니다.")?;
    if sources.len() != 1 {
        return Err("데이터 원본이 하나인 전용 데이터베이스를 선택하세요.".into());
    }
    let source = notion_id(sources[0]["id"].as_str().unwrap_or(""))?;
    let schema = api.call(Method::GET, &format!("data_sources/{source}"), None)?;
    let props = schema["properties"]
        .as_object()
        .ok_or("열 정보를 읽지 못했습니다.")?;
    let title = props
        .iter()
        .find(|(_, v)| v["type"] == "title")
        .ok_or("제목 열이 없습니다.")?
        .0
        .clone();
    if schema["properties"][KEY]["type"] != "rich_text" {
        return Err("Notion에 Keyfolio ID 텍스트 열을 만드세요.".into());
    }
    let columns = OPTIONAL
        .iter()
        .filter_map(|&(k, t)| (schema["properties"][k]["type"] == t).then_some(k))
        .collect();
    let mut query =
        json!({"filter":{"property":KEY,"rich_text":{"starts_with":prefix}},"page_size":100});
    let mut existing = HashMap::new();
    loop {
        let page = api.call(
            Method::POST,
            &format!("data_sources/{source}/query"),
            Some(query.clone()),
        )?;
        for row in page["results"].as_array().ok_or("조회 결과가 없습니다.")? {
            let id = row["properties"][KEY]["rich_text"]
                .as_array()
                .ok_or("ID 열을 읽지 못했습니다.")?
                .iter()
                .filter_map(|v| v["plain_text"].as_str())
                .collect::<String>();
            if existing
                .insert(id, notion_id(row["id"].as_str().unwrap_or(""))?)
                .is_some()
            {
                return Err("중복된 Keyfolio ID가 있습니다. 중복 행을 정리하세요.".into());
            }
        }
        if page["has_more"] == false {
            break;
        }
        query["start_cursor"] = json!(
            page["next_cursor"]
                .as_str()
                .ok_or("조회가 완료되지 않았습니다.")?
        );
    }
    Ok(Plan {
        source,
        title,
        columns,
        existing,
        entries: records,
    })
}

fn publish(api: &Api, plan: Plan) -> Result<Status, String> {
    for (index, e) in plan.entries.iter().enumerate() {
        let mut body = plan.payload(e);
        let result = if let Some(id) = plan.existing.get(&e.id) {
            api.call(Method::PATCH, &format!("pages/{id}"), Some(body))
        } else {
            body["parent"] = json!({"type":"data_source_id","data_source_id":plan.source});
            api.call(Method::POST, "pages", Some(body))
        };
        if let Err(error) = result {
            return Ok(Status::Interrupted(index, error));
        }
    }
    Ok(Status::Sent(plan.entries.len()))
}
enum Status {
    Preview(Plan),
    Sent(usize),
    Interrupted(usize, String),
}

// Network jobs run without a UI locale. Translate only when a message is shown.
#[derive(Default)]
enum Feedback {
    #[default]
    None,
    Text(&'static str),
    Saved(String),
    SaveError(String),
    NotionError(String),
    Sent(usize),
    Interrupted(usize, String),
}

fn notion_error(error: &str) -> String {
    if let Some((status, reason)) = error.split_once(" · ") {
        format!("{status} · {}", tr(reason))
    } else {
        tr(error).to_string()
    }
}

impl Feedback {
    fn text(&self) -> Option<String> {
        Some(match self {
            Self::None => return None,
            Self::Text(key) => tr(key).to_string(),
            Self::Saved(path) => tr("저장 완료 · {path}").replace("{path}", path),
            Self::SaveError(error) => tr("저장 실패 · {error}").replace("{error}", tr(error)),
            Self::NotionError(error) => notion_error(error),
            Self::Sent(n) => {
                tr("{n}개 품목을 Notion에 전송했습니다.").replace("{n}", &n.to_string())
            }
            Self::Interrupted(n, error) => {
                tr("{n}건 완료 후 중단했습니다. {error} 재시도 전에 연결을 다시 확인하세요.")
                    .replace("{n}", &n.to_string())
                    .replace("{error}", &notion_error(error))
            }
        })
    }
}
#[derive(Default)]
pub struct Transfer {
    token: String,
    database: String,
    message: Feedback,
    prefix: String,
    preview: Option<Plan>,
    pending: Option<mpsc::Receiver<Result<Status, String>>>,
}
impl Transfer {
    fn start(
        &mut self,
        ui: &Ui,
        work: impl FnOnce(&Api) -> Result<Status, String> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.message = Feedback::None;
        self.preview = None;
        let token = self.token.trim().to_string();
        let ctx = ui.ctx().clone();
        thread::spawn(move || {
            let result = Client::builder()
                .timeout(Duration::from_secs(25))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .map_err(|_| "Notion 연결을 준비할 수 없습니다.".to_string())
                .and_then(|client| work(&Api { client, token }));
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    pub fn show(&mut self, ui: &mut Ui, items: &[Item], store: &Store) {
        ui.heading(tr("Excel 내보내기"));
        ui.label(tr(
            "품목별 대표 사진 한 장과 사양, 장착 내역, 빌드 이력, 구매 정보, 메모를 저장합니다.",
        ));
        if ui.button(tr("XLSX 저장")).clicked()
            && let Some(path) = rfd::FileDialog::new()
                .set_file_name("Keyfolio.xlsx")
                .add_filter("Excel", &["xlsx"])
                .save_file()
        {
            let path = if path.extension().is_none() {
                path.with_extension("xlsx")
            } else {
                path
            };
            self.message = match export(&path, items, store) {
                Ok(()) => Feedback::Saved(path.display().to_string()),
                Err(e) => Feedback::SaveError(e.to_string()),
            };
        }
        ui.separator();
        ui.heading(tr("Notion에 보내기"));
        ui.label(tr("별도 데이터베이스에 ‘Keyfolio ID’ 텍스트 열을 만드세요. 토큰은 현재 세션에서만 사용합니다."));
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(status) => {
                    self.pending = None;
                    match status {
                        Ok(Status::Preview(plan)) => self.preview = Some(plan),
                        Ok(Status::Sent(n)) => self.message = Feedback::Sent(n),
                        Ok(Status::Interrupted(n, e)) => self.message = Feedback::Interrupted(n, e),
                        Err(e) => self.message = Feedback::NotionError(e),
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ui.spinner();
                    ui.label(tr("Notion 응답을 기다리고 있습니다."));
                    return;
                }
                Err(_) => {
                    self.pending = None;
                    self.message = Feedback::Text("연결이 끊어졌습니다.");
                }
            }
        }
        let db = crate::home::input(
            ui,
            egui::TextEdit::singleline(&mut self.database)
                .desired_width(f32::INFINITY)
                .hint_text(tr("Notion 데이터베이스 링크 또는 ID")),
        );
        let token = crate::home::input(
            ui,
            egui::TextEdit::singleline(&mut self.token)
                .password(true)
                .desired_width(f32::INFINITY)
                .hint_text(tr("Notion 내부 연결 토큰")),
        );
        if db.changed() || token.changed() {
            self.preview = None;
            self.message = Feedback::None;
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !self.token.trim().is_empty(),
                    egui::Button::new(tr("연결 확인 및 미리보기")),
                )
                .clicked()
            {
                let Ok(db) = notion_id(&self.database) else {
                    self.message = Feedback::Text("데이터베이스 주소를 확인하세요.");
                    return;
                };
                let Ok(origin) = store.0.query_row(
                    "SELECT value FROM collection_meta WHERE key='notion_origin'",
                    [],
                    |row| row.get::<_, String>(0),
                ) else {
                    self.message = Feedback::Text("로컬 식별자 확인 실패");
                    return;
                };
                let prefix = format!("kf-{origin}-");
                self.prefix = prefix.clone();
                let rows = entries(items, &prefix);
                self.start(ui, move |api| {
                    collect(api, &db, rows, &prefix).map(Status::Preview)
                });
            }
            if ui.button(tr("토큰 지우기")).clicked() {
                self.token = String::new();
                self.preview = None;
                self.message = Feedback::None;
            }
        });
        if let Some(plan) = &self.preview {
            if plan.entries != entries(items, &self.prefix) {
                self.message = Feedback::Text("품목이 변경되었습니다. 연결을 다시 확인하세요.");
                self.preview = None;
            } else {
                let updates = plan
                    .entries
                    .iter()
                    .filter(|e| plan.existing.contains_key(&e.id))
                    .count();
                ui.label(
                    tr("신규 {new}건 · 갱신 {updates}건 · 삭제 없음")
                        .replace("{new}", &(plan.entries.len() - updates).to_string())
                        .replace("{updates}", &updates.to_string()),
                );
                let columns = std::iter::once(plan.title.as_str())
                    .chain([KEY])
                    .chain(plan.columns.iter().copied())
                    .collect::<Vec<_>>()
                    .join(" · ");
                ui.label(tr("전송할 열 · {columns}").replace("{columns}", &columns));
                egui::ScrollArea::vertical()
                    .max_height(105.)
                    .show(ui, |ui| {
                        for e in &plan.entries {
                            ui.label(format!(
                                "{}   {}",
                                if plan.existing.contains_key(&e.id) {
                                    tr("품목 갱신")
                                } else {
                                    tr("품목 추가")
                                },
                                e.name
                            ));
                        }
                    });
                if ui
                    .add_enabled(
                        !items.is_empty(),
                        egui::Button::new(tr("확인한 품목을 Notion에 전송")),
                    )
                    .clicked()
                    && let Some(plan) = self.preview.take()
                {
                    self.start(ui, move |api| publish(api, plan));
                }
            }
        }
        if let Some(message) = self.message.text() {
            ui.label(message);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transfer_messages_follow_ui_language() {
        use crate::i18n::Language;
        let msg = Feedback::Interrupted(
            3,
            "Notion HTTP 429 · 요청이 많습니다. 잠시 후 다시 확인하세요.".into(),
        );
        for (lang, _) in Language::ALL {
            lang.activate();
            let rendered = msg.text().unwrap();
            assert!(rendered.contains('3') && rendered.contains("Notion HTTP 429"));
            assert_eq!(rendered.contains("요청이"), lang == Language::Korean);
            assert!(!rendered.contains('{'));
        }
        Language::Korean.activate();
    }
    #[test]
    fn notion_fields_are_limited() {
        let mut item = Item::new(Category::Switch);
        item.id = Some(7);
        item.name = "스위치".into();
        item.quantity = 100;
        item.mounted.insert(4, 65);
        item.seller = "SECRET".into();
        item.purchase_date = "2024-02-29".into();
        item.location = "SECRET".into();
        item.notes = "SECRET".into();
        let plan = Plan {
            source: "x".into(),
            title: "이름".into(),
            columns: vec!["잔여", "장착"],
            existing: HashMap::new(),
            entries: entries(&[item], "kf-"),
        };
        let data = plan.payload(&plan.entries[0]);
        assert_eq!(data["properties"]["잔여"]["number"], 35);
        assert!(!data.to_string().contains("SECRET"));
        assert!(!data.to_string().contains("2024-02-29"));
        assert_eq!(
            notion_id("https://notion.so/team/abc0123456789abcdef0123456789abcdef?v=test").unwrap(),
            "0123456789abcdef0123456789abcdef"
        );
    }
    #[test]
    fn xlsx_restores_cover_build_and_links_without_overwriting_stock() {
        let blank = || Store::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
        let mut source = blank();
        let png = |color| {
            crate::photo::encode(image::DynamicImage::ImageRgba8(
                image::RgbaImage::from_pixel(20, 10, image::Rgba(color)),
            ))
            .unwrap()
        };
        let cover = png([122, 100, 220, 255]);
        let mut switches = Item::new(Category::Switch);
        switches.name = "리니어".into();
        switches.quantity = 90;
        switches.gallery.push(png([200, 100, 50, 255]));
        switches.price = Some(12345678);
        switches.variant = "35±2".into();
        switches.bottom_out = "45".into();
        switches.currency = "CNY".into();
        switches.purchase_date = "2024-02-29".into();
        switches.extra.push(("스프링".into(), "20mm".into()));
        let sid = source.save(&switches, Some(&cover)).unwrap();
        let mut caps = Item::new(Category::Keycaps);
        caps.name = "PBT".into();
        let cid = source.save(&caps, None).unwrap();
        let mut board = Item::new(Category::Keyboard);
        board.name = "65%".into();
        board.modes = [true; 3];
        board.cap_links.insert(cid);
        board.mounted.insert(sid, 67);
        let bid = source.save(&board, None).unwrap();
        board.id = Some(bid);
        board.mounted.insert(sid, 68);
        source.save(&board, None).unwrap();
        let file =
            std::env::temp_dir().join(format!("keyfolio-roundtrip-{}.xlsx", std::process::id()));
        export(&file, &source.load().unwrap(), &source).unwrap();
        let bytes = std::fs::read(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        let mut dest = blank();
        let mut existing = Item::new(Category::Artisan);
        existing.name = "기존 품목".into();
        dest.save(&existing, None).unwrap();
        let plan = crate::sheet_plan::read(&bytes, &dest.load().unwrap()).unwrap();
        assert!(plan.errors.is_empty(), "{:?}", plan.errors);
        assert_eq!(dest.import_sheet(&plan, false).unwrap(), 3);
        let items = dest.load().unwrap();
        let sw = items
            .iter()
            .find(|i| i.category == Category::Switch)
            .unwrap();
        let keyboard = items
            .iter()
            .find(|i| i.category == Category::Keyboard)
            .unwrap();
        let id = sw.id.unwrap();
        assert_ne!(sid, id);
        assert_eq!(dest.photo(id).unwrap(), Some(cover));
        assert!(crate::gallery::load(&dest, id).unwrap().is_empty());
        assert_eq!(sw.remaining(), 22);
        assert_eq!(sw.price, switches.price);
        assert_eq!(sw.variant, switches.variant);
        assert_eq!(sw.bottom_out, switches.bottom_out);
        assert_eq!(sw.extra, switches.extra);
        assert_eq!(sw.purchase_date, switches.purchase_date);
        assert_eq!(keyboard.mounted[&id], 68);
        assert_eq!(keyboard.cap_links.len(), 1);
        assert_eq!(keyboard.modes, [true; 3]);
        assert_eq!(
            dest.history(keyboard.id.unwrap()).unwrap(),
            source.history(bid).unwrap()
        );
        let mut duplicates = crate::sheet_plan::read(&bytes, &items).unwrap();
        assert_eq!(dest.import_sheet(&duplicates, false).unwrap(), 0);
        duplicates
            .rows
            .last_mut()
            .unwrap()
            .row
            .links
            .push(("missing".into(), 1));
        assert!(dest.import_sheet(&duplicates, true).is_err());
        assert_eq!(dest.load().unwrap(), items);
    }
    #[test]
    fn workbook_export() {
        let mut db = Store::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
        let mut i = Item::new(Category::Keyboard);
        i.name = "=1+2".into();
        i.price = Some(125000);
        i.disposal_price = Some(12345678);
        i.disposal_currency = "USD".into();
        i.purchase_date = "2024-02-29".into();
        db.save(&i, None).unwrap();
        let file = std::env::temp_dir().join(format!("keyfolio-test-{}.xlsx", std::process::id()));
        export(&file, &db.load().unwrap(), &db).unwrap();
        let bytes = std::fs::read(&file).unwrap();
        assert!(bytes.starts_with(b"PK"));
        let plan = crate::sheet_plan::read(&bytes, &[]).unwrap();
        assert!(plan.errors.is_empty(), "{:?}", plan.errors);
        let saved = &plan.rows[0].row.item;
        assert_eq!(saved.price, i.price);
        assert_eq!(saved.disposal_price, i.disposal_price);
        assert_eq!(saved.disposal_code(), "USD");
        std::fs::remove_file(file).unwrap();
    }
}
