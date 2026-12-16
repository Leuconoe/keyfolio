use super::{Plan, Row, date};
use crate::model::{Category, Item, parse_price};
use calamine::{Data, Reader, Xlsx};
use std::io::Cursor;

fn normalized(s: &str) -> String {
    s.split_whitespace()
        .collect::<String>()
        .to_ascii_lowercase()
}

fn category(sheet: &str) -> Option<Category> {
    match sheet {
        "키보드" | "커스텀키보드" | "완제키보드" | "keyboard" | "keyboards" => {
            Some(Category::Keyboard)
        }
        "스위치" | "커스텀스위치" | "switch" | "switches" => Some(Category::Switch),
        "키캡" | "키캡세트" | "keycaps" | "keycap" => Some(Category::Keycaps),
        "아티산" | "아티산키캡" | "artisan" | "artisans" => Some(Category::Artisan),
        "액세서리"
        | "악세사리"
        | "액세서리·비품"
        | "악세&비품"
        | "비품"
        | "accessory"
        | "accessories" => Some(Category::Accessory),
        _ => None,
    }
}

// 열 순서와 관계없이 실제 구매가를 우선한다. 스위치 시트의 '가격'은 정가다.
fn column(headers: &[String], aliases: &[&str]) -> Option<usize> {
    aliases
        .iter()
        .find_map(|name| headers.iter().position(|s| s == name))
}

const NAMES: &[&str] = &[
    "품목명",
    "모델명",
    "이름",
    "제품명",
    "상품명",
    "명칭",
    "name",
    "model",
];
const PRICES: &[&str] = &[
    "구매가",
    "총구매가",
    "구매금액",
    "구입가",
    "금액",
    "가격",
    "price",
];

fn modes(value: &str) -> [bool; 3] {
    let text = normalized(value);
    if ["트라이모드", "3모드", "trimode", "tri-mode"]
        .iter()
        .any(|s| text.contains(s))
    {
        return [true; 3];
    }
    [
        text.contains("유선")
            || text.contains("유무선")
            || text.contains("wired")
            || text.contains("usb"),
        text.contains("동글") || text.contains("2.4g"),
        text.contains("블루투스") || text.contains("bluetooth") || text.contains("bt"),
    ]
}

fn map_row(
    sheet: &str,
    number: u32,
    mut item: Item,
    labels: &[String],
    headers: &[String],
    cells: &[Data],
    name_col: usize,
) -> Row {
    let price_col = column(headers, PRICES);
    let mut warnings = Vec::new();
    for (i, header) in headers.iter().enumerate() {
        let key = header.as_str();
        let cell = cells.get(i).unwrap_or(&Data::Empty);
        if i == name_col || matches!(key, "" | "순번" | "번호" | "no" | "no." | "id") {
            continue;
        }
        let value = cell.to_string().trim().to_owned();
        if matches!(key, "수량" | "보유수량" | "개수" | "quantity" | "qty") {
            let n = value.trim_end_matches('개').trim().parse::<i64>();
            match n {
                Ok(n @ 1..=999_999) if item.category != Category::Keyboard || n == 1 => {
                    item.quantity = n
                }
                _ => {
                    warnings.push("수량 1개로 가정");
                    item.extra.push((
                        "원본 수량".into(),
                        if value.is_empty() {
                            "미기재".into()
                        } else {
                            value
                        },
                    ));
                }
            }
            continue;
        }
        if value.is_empty() {
            continue;
        }
        match key {
            _ if Some(i) == price_col => {
                let amount = value.trim_start_matches('₩').trim_end_matches('원').trim();
                if let Ok(Some(price)) = parse_price(amount) {
                    item.price = Some(price);
                } else {
                    warnings.push("구매가 원문 보존");
                    item.extra.push(("원본 구매가".into(), value));
                }
            }
            "통화" | "통화코드" | "currency" => {
                item.currency = match value.as_str() {
                    "원" | "원화" | "₩" => "KRW".into(),
                    "달러" | "$" => "USD".into(),
                    "위안" | "위안화" => "CNY".into(),
                    _ => value.to_ascii_uppercase(),
                }
            }
            "구입일자" | "구입일" | "구매일" | "구매일자" | "purchasedate" => {
                item.purchase_date = date(cell)
            }
            "제조사" | "브랜드" | "작가" | "메이커" | "maker" | "brand" => {
                item.maker = value
            }
            "작가명(메이커)" | "작가명" if item.maker.is_empty() => item.maker = value,
            "입수경로" | "구매처" | "판매자" | "seller" => item.seller = value,
            "보관위치" | "보관장소" | "장착위치" | "location" => item.location = value,
            "비고" | "메모" | "특이사항" | "notes" => {
                if !item.notes.is_empty() {
                    item.notes.push('\n');
                }
                item.notes.push_str(&value);
            }
            "구분" | "하위분류" | "하위카테고리" | "subgroup" => item.subgroup = value,
            "색상" | "color" => item.color = value,
            "배열" | "레이아웃" | "layout" if item.category == Category::Keyboard => {
                item.spec = value
            }
            "하우징" | "하우징재질" if item.category == Category::Keyboard => {
                item.variant = value
            }
            "장착키캡" | "키캡" => item.keycaps = value,
            "스위치정보" | "장착스위치" | "스위치" => item.switch_name = value,
            "결합방식" | "마운트" => item.mount = value,
            "보강판" => item.plate = value,
            "튜닝내역" | "튜닝" | "폼및하우징튜닝" => item.tuning = value,
            "연결모드" | "연결방식" => {
                item.modes = modes(&value);
                item.extra.push((labels[i].clone(), value));
            }
            "타입" | "타입/윤활" if item.category == Category::Switch => {
                if item.subgroup.is_empty() {
                    item.subgroup.clone_from(&value);
                }
                item.spec = value;
            }
            "키압" if item.category == Category::Switch && item.variant.is_empty() => {
                item.variant = value
            }
            "프로파일" | "조형" | "조형(sculpt)" | "종류" | "spec" => item.spec = value,
            "재질" | "재질타입" | "컬러웨이" | "규격" | "규격/색상"
                if item.category != Category::Switch =>
            {
                item.variant = value
            }
            "variant" => item.variant = value,
            // 상태, 체결 키보드, 단가 등은 보관하되 이름으로 재고 관계를 추정하지 않는다.
            _ => item.extra.push((labels[i].clone(), value)),
        }
    }
    let mut source = format!("{sheet} {number}행");
    if !warnings.is_empty() {
        source.push_str(&format!(" ({})", warnings.join(", ")));
    }
    Row {
        source,
        key: format!("{sheet}:{number}"),
        item,
        sheet: sheet.to_owned(),
        number,
        ..Default::default()
    }
}

pub(super) fn parse(book: &mut Xlsx<Cursor<&[u8]>>) -> Result<Plan, String> {
    let mut plan = Plan::default();
    for sheet in book.sheet_names() {
        let title = normalized(&sheet);
        let Some(cat) = category(&title) else {
            continue;
        };
        let mut columns = None;
        let mut has_data = false;
        super::stream(book, &sheet, |cells, number| {
            has_data = true;
            let Some((labels, headers, name_col)) = &columns else {
                if number <= 2 {
                    let labels = cells
                        .iter()
                        .map(|c| c.to_string().trim().to_owned())
                        .collect::<Vec<_>>();
                    let headers = labels.iter().map(|v| normalized(v)).collect::<Vec<_>>();
                    if let Some(name_col) = column(&headers, NAMES) {
                        columns = Some((labels, headers, name_col));
                    }
                }
                return Ok(());
            };
            let Some(cell) = cells.get(*name_col) else {
                return Ok(());
            };
            if matches!(cell, Data::Error(_)) {
                plan.errors
                    .push(format!("{sheet} {number}행의 품목명 셀 오류를 수정하세요."));
                return Ok(());
            }
            let name = cell.to_string().trim().to_owned();
            let key = normalized(&name);
            if matches!(
                key.as_str(),
                "" | "-" | "합계" | "소계" | "총계" | "총합" | "total" | "subtotal"
            ) || key == headers[*name_col]
            {
                return Ok(());
            }
            let mut item = Item::new(cat);
            item.name = name;
            item.custom = title.starts_with("커스텀");
            plan.rows.push(map_row(
                &sheet, number, item, labels, headers, cells, *name_col,
            ));
            Ok(())
        })?;
        if has_data && columns.is_none() {
            plan.errors.push(format!(
                "{sheet} 시트에서 품목명, 이름 또는 모델명 열을 찾을 수 없습니다."
            ));
        }
    }
    Ok(plan)
}

#[test]
fn legacy_purchase_totals_and_text_links_stay_distinct() {
    let labels = [
        "이름",
        "체결 키보드",
        "상태",
        "개당\n구매가",
        "구매가",
        "가격",
        "수량",
        "통화",
    ]
    .map(String::from);
    let headers = labels.each_ref().map(|label| normalized(label));
    let mut cells = [
        "Linear", "Board", "보관", "1", "90.25", "120", "90개", "usd",
    ]
    .map(|s| Data::String(s.into()));
    let read = |data: &[Data]| {
        let mut item = Item::new(Category::Switch);
        item.name = data[0].to_string();
        map_row("스위치", 3, item, &labels, &headers, data, 0)
    };
    let row = read(&cells);
    assert_eq!(row.key, "스위치:3");
    assert_eq!(row.item.quantity, 90);
    assert_eq!(row.item.price, Some(902500));
    assert_eq!(row.item.currency, "USD");
    assert!(row.links.is_empty());
    assert!(
        row.item
            .extra
            .contains(&("체결 키보드".into(), "Board".into()))
    );
    assert!(row.item.extra.contains(&("상태".into(), "보관".into())));
    cells[4] = Data::String("미정".into());
    cells[6] = Data::Empty;
    let row = read(&cells);
    assert_eq!(row.item.price, None);
    assert_eq!(row.item.quantity, 1);
    assert!(row.source.contains("수량 1개로 가정"));
    assert!(
        row.item
            .extra
            .contains(&("원본 구매가".into(), "미정".into()))
    );
}
