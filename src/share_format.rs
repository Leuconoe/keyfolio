//! 데스크톱과 웹에서 사용하는 공개 컬렉션. DB 스키마와 분리하여 공개 필드만 주고받는다.
use crate::{
    model::{Category, Item},
    sheet_plan::{self, Preview},
    xlsx,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

pub const MAX: usize = 32 * 1024 * 1024;
pub const TOO_BIG: &str = "공유 코드가 32 MiB를 초과합니다.";
pub const INVALID: &str = "올바른 Keyfolio 공유 코드를 선택하세요.";
const FORMAT: &str = "keyfolio.collection.v1";
const FIELDS: &[&str] = &[
    "category",
    "name",
    "maker",
    "quantity",
    "subgroup",
    "custom",
    "modes",
    "keycaps",
    "switch_name",
    "color",
    "spec",
    "variant",
    "bottom_out",
    "mount",
    "tuning",
    "plate",
];

#[derive(Serialize, Deserialize)]
pub struct Record {
    pub id: i64,
    pub item: Value,
    pub links: Vec<(i64, i64)>,
    pub photo: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Collection {
    format: String,
    items: Vec<Record>,
}

fn public(item: &mut Value) -> Result<(), String> {
    let map = item.as_object_mut().ok_or(INVALID)?;
    if !map.contains_key("category") || !map.contains_key("name") {
        return Err(INVALID.into());
    }
    // 엑셀에서 넘어온 원본 구매가나 자유 입력 메모가 사용자 항목에 남아 있을 수 있다.
    map.retain(|key, _| FIELDS.contains(&key.as_str()));
    Ok(())
}

pub fn encode(mut items: Vec<Record>) -> Result<String, String> {
    if items.is_empty() {
        return Err("공유할 품목이 없습니다.".into());
    }
    if items.len() > 10000 {
        return Err(TOO_BIG.into());
    }
    // 로컬 DB 번호 대신 이 공유본 안에서만 쓰는 번호를 부여한다.
    let ids: HashMap<_, _> = items
        .iter()
        .enumerate()
        .map(|(i, row)| (row.id, i as i64 + 1))
        .collect();
    for row in &mut items {
        public(&mut row.item)?;
        row.id = ids[&row.id];
        for (key, _) in &mut row.links {
            *key = *ids.get(key).ok_or(INVALID)?;
        }
    }
    let data = serde_json::to_vec(&Collection {
        format: FORMAT.into(),
        items,
    })
    .map_err(|_| INVALID)?;
    if data.len() > MAX / 4 * 3 {
        return Err(TOO_BIG.into());
    }
    Ok(STANDARD.encode(data))
}

pub fn decode(text: &str, existing: &[Item]) -> Result<Preview, String> {
    if text.len() > MAX {
        return Err(TOO_BIG.into());
    }
    let text = text.trim().trim_start_matches('\u{feff}');
    let bytes = STANDARD
        .decode(text.split_ascii_whitespace().collect::<String>())
        .map_err(|_| INVALID)?;
    let data: Collection = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
    if data.format != FORMAT || data.items.is_empty() || data.items.len() > 10000 {
        return Err(INVALID.into());
    }
    let mut plan = xlsx::Plan::default();
    let mut covers = HashMap::new();
    for mut row in data.items {
        if row.id <= 0 || row.links.len() > 10000 {
            return Err(INVALID.into());
        }
        public(&mut row.item)?;
        let mut item: Item = serde_json::from_value(row.item).map_err(|_| INVALID)?;
        item.currency = "KRW".into();
        if !row.links.is_empty() && item.category != Category::Keyboard {
            return Err(INVALID.into());
        }
        let key = row.id.to_string();
        if let Some(photo) = row.photo {
            let bytes = STANDARD.decode(photo).map_err(|_| INVALID)?;
            // 양쪽 앱이 생성하는 PNG의 크기를 디코더에 전달하기 전에 확인한다.
            if bytes.len() < 33
                || bytes.len() > 4 * 1024 * 1024
                || !bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
                || !bytes[16..24]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|size| (1..=640).contains(&u32::from_be_bytes(*size)))
            {
                return Err(INVALID.into());
            }
            covers.insert(key.clone(), bytes);
        }
        plan.rows.push(xlsx::Row {
            source: format!("#{key}"),
            key,
            item,
            links: row
                .links
                .into_iter()
                .map(|(id, n)| (id.to_string(), n))
                .collect(),
            ..Default::default()
        });
    }
    xlsx::validate(&mut plan);
    if !plan.errors.is_empty() {
        return Err(INVALID.into());
    }
    Ok(sheet_plan::assemble(
        plan.rows,
        plan.errors,
        existing,
        |r| covers.remove(&r.key),
    ))
}
