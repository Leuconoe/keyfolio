//! 데스크톱과 웹에서 공통으로 읽는 등록 계획. 파일 안의 ID는 DB의 ID와 별개다.
use crate::model::{Category, Item, MODES, parse_price};
use calamine::{Data, ExcelDateTime, ExcelDateTimeType, Reader, Xlsx};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::io::Cursor;

#[path = "xlsx/legacy.rs"]
mod legacy;

#[derive(Default, Serialize)]
pub struct Plan {
    pub rows: Vec<Row>,
    pub errors: Vec<String>,
}

#[derive(Default, Serialize)]
pub struct Row {
    pub source: String,
    pub sheet: String,
    pub number: u32,
    pub key: String,
    pub item: Item,
    pub links: Vec<(String, i64)>,
    pub history: Vec<(String, String)>,
}

type Book<'a> = Xlsx<Cursor<&'a [u8]>>;

fn excel_time(value: &Data) -> Option<String> {
    let serial = match value {
        Data::DateTime(dt) if dt.is_datetime() => *dt,
        Data::Float(n) => ExcelDateTime::new(*n, ExcelDateTimeType::DateTime, false),
        Data::Int(n) => ExcelDateTime::new(*n as f64, ExcelDateTimeType::DateTime, false),
        _ => return None,
    };
    if !(0.0..2_958_466.0).contains(&serial.as_f64()) {
        return None;
    }
    let (y, m, d, hour, min, sec, _) = serial.to_ymd_hms_milli();
    Some(format!("{y:04}-{m:02}-{d:02} {hour:02}:{min:02}:{sec:02}"))
}

// 잘못된 값은 빈칸으로 버리지 않고 Item::validate에서 오류로 표시한다.
pub(super) fn date(value: &Data) -> String {
    if let Some(dt) = excel_time(value) {
        return dt[..10].to_owned();
    }
    let raw = value.to_string();
    let text = raw.trim();
    if text.len() == 8 && text.bytes().all(|b| b.is_ascii_digit()) {
        return format!("{}-{}-{}", &text[..4], &text[4..6], &text[6..]);
    }
    // 일부 편집기는 날짜 셀을 UTC 자정으로 기록한다. 구매일은 현지 시각으로 변환하지 않는다.
    let timestamp = text
        .strip_suffix('Z')
        .filter(|s| s.contains('T'))
        .unwrap_or(text);
    if let Ok(dt) = timestamp.parse::<jiff::civil::DateTime>() {
        return dt.date().to_string();
    }
    let mut parts = text
        .trim_end_matches('.')
        .split(['-', '/', '.'])
        .map(str::trim);
    if let (Some(year), Some(month), Some(day), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
        && year.len() == 4
    {
        return format!("{year}-{month:0>2}-{day:0>2}");
    }
    text.to_owned()
}

pub fn parse(bytes: &[u8]) -> Result<Plan, String> {
    if bytes.len() > 128 * 1024 * 1024 {
        return Err("128 MiB 이하의 XLSX 파일을 선택하세요.".into());
    }
    let mut book = Xlsx::new(Cursor::new(bytes))
        .map_err(|_| "XLSX 파일을 열 수 없습니다. 파일 형식과 암호 설정을 확인하세요.")?;
    let mut plan = if book.sheet_names().iter().any(|s| s == "소장품") {
        standard(&mut book)?
    } else {
        legacy::parse(&mut book)?
    };
    for row in &mut plan.rows {
        row.item.normalize_switch_pressures();
    }
    validate(&mut plan);
    Ok(plan)
}

struct Record<'a> {
    columns: &'a HashMap<String, usize>,
    cells: &'a [Data],
}

impl Record<'_> {
    fn cell(&self, name: &str) -> &Data {
        self.columns
            .get(name)
            .and_then(|&i| self.cells.get(i))
            .unwrap_or(&Data::Empty)
    }

    fn text(&self, name: &str) -> String {
        self.cell(name).to_string().trim().to_owned()
    }

    fn id(&self, name: &str) -> Result<String, String> {
        self.text(name)
            .parse::<i64>()
            .ok()
            .filter(|&n| n > 0)
            .map(|id| id.to_string())
            .ok_or_else(|| format!("{name}는 양의 정수여야 합니다."))
    }

    fn count(&self, name: &str) -> Result<i64, String> {
        self.text(name)
            .parse()
            .map_err(|_| format!("{name}에 정수를 입력하세요."))
    }
}

fn sheet(
    book: &mut Book<'_>,
    name: &str,
    required: &[&str],
    errors: &mut Vec<String>,
    mut visit: impl FnMut(&Record<'_>, u32) -> Result<(), String>,
) -> Result<(), String> {
    if !book.sheet_names().iter().any(|s| s == name) {
        return Ok(());
    }
    let mut columns = HashMap::new();
    stream(book, name, |cells, number| {
        if columns.is_empty() {
            for (i, cell) in cells.iter().enumerate() {
                let label = cell.to_string().trim().to_owned();
                if !label.is_empty() && columns.insert(label.clone(), i).is_some() {
                    return Err(format!("{name} 시트에 {label} 열이 중복됩니다."));
                }
            }
            for &label in required {
                if !columns.contains_key(label) {
                    return Err(format!("{name} 시트에서 {label} 열을 찾을 수 없습니다."));
                }
            }
        } else {
            let record = Record {
                columns: &columns,
                cells,
            };
            let result = if cells.iter().any(|c| matches!(c, Data::Error(_))) {
                Err("셀 오류를 수정하세요.".into())
            } else {
                visit(&record, number)
            };
            if let Err(error) = result {
                errors.push(format!("{name} {number}행 · {error}"));
            }
        }
        Ok(())
    })?;
    if columns.is_empty() && name == "소장품" {
        return Err("소장품 시트의 열 이름을 확인하세요.".into());
    }
    Ok(())
}

// 범위 전체를 직사각형으로 할당하지 않고 현재 행만 메모리에 둔다.
pub(super) fn stream(
    book: &mut Book<'_>,
    name: &str,
    mut visit: impl FnMut(&[Data], u32) -> Result<(), String>,
) -> Result<(), String> {
    let fail = |_| format!("{name} 시트를 읽을 수 없습니다.");
    let mut reader = book.worksheet_cells_reader(name).map_err(fail)?;
    let mut current = 0;
    let mut cells: Vec<Data> = Vec::new();
    let mut text_limit = 32 * 1024 * 1024usize;
    loop {
        let next = reader.next_cell().map_err(fail)?;
        if next.as_ref().is_none_or(|c| c.get_position().0 != current) && !cells.is_empty() {
            visit(&cells, current + 1)?;
            cells.clear();
        }
        let Some(cell) = next else { break };
        let (row, col) = cell.get_position();
        if row >= 50_000 || col >= 256 {
            return Err(format!("{name} 시트는 50,000행과 256열까지 지원합니다."));
        }
        current = row;
        let data = Data::from(cell.get_value().clone());
        if data == Data::Empty || matches!(&data, Data::String(s) if s.trim().is_empty()) {
            continue;
        }
        if let Data::String(s) = &data {
            text_limit = text_limit
                .checked_sub(s.len())
                .ok_or_else(|| format!("{name} 시트의 텍스트가 너무 많습니다."))?;
        }
        let index = col as usize;
        if cells.len() <= index {
            cells.resize(index + 1, Data::Empty);
        }
        cells[index] = data;
    }
    Ok(())
}

fn detail(item: &mut Item, label: String, value: String) -> Result<(), String> {
    let (a, b) = item.category.fields();
    match label.as_str() {
        "" => return Err("항목 이름을 입력하세요.".into()),
        s if s == a => item.spec = value,
        s if s == b && (item.category != Category::Switch || item.variant.is_empty()) => {
            item.variant = value
        }
        "커스텀" => {
            item.custom = match value.as_str() {
                "예" => true,
                "아니요" => false,
                _ => return Err("커스텀에는 예 또는 아니요를 입력하세요.".into()),
            }
        }
        "연결 모드" => {
            for mode in value.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                if mode == "트라이모드" {
                    item.modes = [true; 3];
                } else if let Some(i) = MODES.iter().position(|m| *m == mode) {
                    item.modes[i] = true;
                } else {
                    return Err("연결 모드를 확인하세요.".into());
                }
            }
        }
        "색상" => item.color = value,
        "바닥압 (gf)" if item.bottom_out.is_empty() => item.bottom_out = value,
        "결합 방식" => item.mount = value,
        "폼 및 하우징 튜닝" => item.tuning = value,
        "보강판" => item.plate = value,
        "키캡 직접 입력" => item.keycaps = value,
        "스위치 직접 입력" => item.switch_name = value,
        _ => item.extra.push((label, value)),
    }
    Ok(())
}

fn standard(book: &mut Book<'_>) -> Result<Plan, String> {
    let mut plan = Plan::default();
    let mut index = HashMap::new();
    let mut expected = Vec::new();
    sheet(
        book,
        "소장품",
        &["품목명", "분류"],
        &mut plan.errors,
        |r, n| {
            let key = if r.text("ID").is_empty() {
                format!("row-{n}")
            } else {
                r.id("ID")?
            };
            let label = r.text("분류");
            let category = Category::ALL
                .into_iter()
                .find(|c| c.label() == label)
                .ok_or("분류를 확인하세요.")?;
            let mut item = Item::new(category);
            item.name = r.text("품목명");
            item.subgroup = r.text("하위 분류");
            item.maker = r.text("제조사");
            if !r.text("보유").is_empty() {
                item.quantity = r.count("보유")?;
            }
            if !r.text("통화").is_empty() {
                item.currency = r.text("통화").to_ascii_uppercase();
            }
            item.price = parse_price(&r.text("총 구매가"))?;
            item.disposal_price = parse_price(&r.text("처분 금액"))?;
            if item.disposed() {
                item.disposal_currency = r.text("처분 통화").to_ascii_uppercase();
            }
            item.seller = r.text("구매처");
            item.location = r.text("보관 위치");
            item.notes = r.cell("메모").to_string();
            item.purchase_date = date(r.cell("구매일자"));
            for column in ["장착", "잔여"] {
                if !r.text(column).is_empty() {
                    expected.push((plan.rows.len(), column, r.count(column)?));
                }
            }
            index.insert(key.clone(), plan.rows.len());
            plan.rows.push(Row {
                source: format!("소장품 {n}행"),
                sheet: "소장품".into(),
                number: n,
                key,
                item,
                ..Row::default()
            });
            Ok(())
        },
    )?;
    let find = |key: &str| {
        index
            .get(key)
            .copied()
            .ok_or_else(|| format!("소장품에서 ID {key}을 찾을 수 없습니다."))
    };
    sheet(
        book,
        "상세 사양",
        &["ID", "항목", "값"],
        &mut plan.errors,
        |r, _| {
            let i = find(&r.id("ID")?)?;
            detail(&mut plan.rows[i].item, r.text("항목"), r.text("값"))
        },
    )?;
    let mut usage = vec![0; plan.rows.len()];
    sheet(
        book,
        "장착 내역",
        &["키보드 ID", "부품 ID", "장착 수량"],
        &mut plan.errors,
        |r, _| {
            let board = find(&r.id("키보드 ID")?)?;
            let key = r.id("부품 ID")?;
            let part = find(&key)?;
            let category = r.text("분류");
            if !category.is_empty() && category != plan.rows[part].item.category.label() {
                return Err("소장품과 부품 분류가 다릅니다.".into());
            }
            let count = r.count("장착 수량")?;
            if !(1..=999999).contains(&count) {
                return Err("장착 수량은 1~999999개여야 합니다.".into());
            }
            plan.rows[board].links.push((key, count));
            usage[part] += count;
            Ok(())
        },
    )?;
    for (i, column, value) in expected {
        let Some(row) = plan.rows.get(i) else {
            continue;
        };
        let actual = if column == "장착" {
            usage[i]
        } else {
            row.item.quantity.saturating_sub(usage[i])
        };
        if value != actual {
            plan.errors.push(format!(
                "{} · {column} 수량이 장착 내역과 다릅니다.",
                row.source
            ));
        }
    }
    sheet(
        book,
        "빌드 이력",
        &["키보드 ID", "저장 일시 (현지)", "당시 구성"],
        &mut plan.errors,
        |r, _| {
            let i = find(&r.id("키보드 ID")?)?;
            let when = "저장 일시 (현지)";
            let raw = excel_time(r.cell(when)).unwrap_or_else(|| r.text(when));
            let dt = raw
                .parse::<jiff::civil::DateTime>()
                .map_err(|_| "저장 일시를 확인하세요.")?;
            let summary = r.text("당시 구성");
            if plan.rows[i].item.category != Category::Keyboard || summary.is_empty() {
                return Err("빌드 이력의 키보드와 당시 구성을 확인하세요.".into());
            }
            plan.rows[i]
                .history
                .push((dt.strftime("%Y-%m-%d %H:%M:%S").to_string(), summary));
            Ok(())
        },
    )?;
    for row in &mut plan.rows {
        row.history.sort_by(|a, b| b.0.cmp(&a.0));
    }
    Ok(plan)
}

pub(crate) fn validate(plan: &mut Plan) {
    let mut items = HashMap::new();
    for row in &plan.rows {
        if row.key.is_empty() || items.insert(&row.key, &row.item).is_some() {
            plan.errors
                .push(format!("{} · ID가 없거나 중복됩니다.", row.source));
        }
        if let Err(e) = row.item.validate() {
            plan.errors.push(format!("{} · {e}", row.source));
        }
    }
    let mut totals = HashMap::<&String, i64>::new();
    for row in &plan.rows {
        let mut seen = HashSet::new();
        let mut caps = false;
        for (key, count) in &row.links {
            let Some(part) = items.get(key) else {
                plan.errors
                    .push(format!("{} · 연결할 부품을 찾을 수 없습니다.", row.source));
                continue;
            };
            let allowed = match part.category {
                Category::Switch | Category::Accessory => true,
                Category::Keycaps if !caps && *count == 1 => {
                    caps = true;
                    true
                }
                _ => false,
            };
            if row.item.category != Category::Keyboard
                || row.item.disposed()
                || part.disposed()
                || !allowed
                || !(1..=999999).contains(count)
                || !seen.insert(key)
            {
                plan.errors.push(format!(
                    "{} · 장착 대상, 수량이나 중복 연결을 확인하세요.",
                    row.source
                ));
                continue;
            }
            let total = totals.entry(key).or_default();
            *total += count;
            if *total > part.quantity {
                plan.errors.push(format!(
                    "{} · {} 장착 수량이 보유 수량을 초과했습니다.",
                    row.source, part.name
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_accept_excel_epochs_and_korean_date_strings() {
        for (value, epoch) in [(45943.5, false), (44481.5, true)] {
            let serial = ExcelDateTime::new(value, ExcelDateTimeType::DateTime, epoch);
            assert_eq!(date(&Data::DateTime(serial)), "2025-10-13");
        }
        for text in [
            "2025. 1. 2.",
            "2025/01/02",
            "20250102",
            "2025-01-02T13:00:00",
        ] {
            assert_eq!(date(&Data::String(text.into())), "2025-01-02");
        }
        assert_eq!(date(&Data::Empty), "");
        assert_eq!(
            date(&Data::DateTimeIso("2026-03-15T00:00:00.000Z".into())),
            "2026-03-15"
        );
        assert_eq!(date(&Data::String("잘못된 날짜".into())), "잘못된 날짜");
    }

    #[test]
    fn stock_is_shared_across_boards_and_ids_are_unique() {
        let row = |key: &str, category| {
            let mut item = Item::new(category);
            item.name = key.to_owned();
            Row {
                key: key.to_owned(),
                item,
                ..Default::default()
            }
        };
        let mut plan = Plan::default();
        plan.rows.push(row("1", Category::Switch));
        plan.rows[0].item.quantity = 90;
        for key in ["2", "3"] {
            let mut board = row(key, Category::Keyboard);
            board.links.push(("1".into(), 45));
            plan.rows.push(board);
        }
        validate(&mut plan);
        assert!(plan.errors.is_empty());
        plan.rows[2].links[0].1 += 1;
        validate(&mut plan);
        assert!(plan.errors.iter().any(|s| s.contains("초과")));
        plan.rows.push(row("1", Category::Keycaps));
        validate(&mut plan);
        assert!(plan.errors.iter().any(|s| s.contains("중복")));
    }
}
