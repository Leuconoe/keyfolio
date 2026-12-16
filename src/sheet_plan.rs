//! 데스크톱과 브라우저가 같은 파일 검증, 중복 판정, 장착 순서를 사용한다.
use crate::{
    model::{Category, Item},
    sheet_photos, xlsx,
};
use serde::Serialize;
use std::{collections::HashSet, io::Cursor};

pub const MAX_SIZE: usize = 128 * 1024 * 1024;

#[derive(Serialize)]
pub struct Entry {
    #[serde(flatten)]
    pub row: xlsx::Row,
    pub skip: bool,
    #[serde(skip)]
    pub photo: Option<Vec<u8>>,
}

#[derive(Serialize)]
pub struct Preview {
    pub rows: Vec<Entry>,
    pub errors: Vec<String>,
}

fn identity(i: &Item) -> [String; 8] {
    let custom = if i.custom { "custom" } else { "" };
    [
        i.category.label(),
        &i.maker,
        &i.name,
        &i.spec,
        &i.variant,
        &i.bottom_out,
        &i.color,
        custom,
    ]
    .map(|s| s.trim().to_lowercase())
}

pub fn read(bytes: &[u8], existing: &[Item]) -> Result<Preview, String> {
    if bytes.len() > MAX_SIZE {
        return Err("128 MiB 이하의 XLSX 파일을 선택해 주세요.".into());
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|_| "올바른 XLSX 파일을 선택해 주세요.")?;
    if zip.len() > 12000 {
        return Err("파일에 포함된 항목이 너무 많습니다.".into());
    }
    let mut total = 0u64;
    for index in 0..zip.len() {
        let part = zip
            .by_index_raw(index)
            .map_err(|_| "압축 파일을 읽을 수 없습니다.")?;
        total = total.saturating_add(part.size());
        if total > 384 * 1024 * 1024 || part.size() > MAX_SIZE as u64 {
            return Err("압축을 푼 엑셀 파일이 너무 큽니다.".into());
        }
    }
    drop(zip);
    let xlsx::Plan { rows, errors } = xlsx::parse(bytes)?;
    if rows.is_empty() && errors.is_empty() {
        return Err("등록할 수 있는 품목이 없습니다.".into());
    }
    let wanted = rows.iter().map(|r| (r.sheet.clone(), r.number)).collect();
    let mut photos = if errors.is_empty() {
        sheet_photos::extract(bytes, &wanted)?
    } else {
        Default::default()
    };
    Ok(assemble(rows, errors, existing, |row| {
        photos.remove(&(row.sheet.clone(), row.number))
    }))
}

pub(crate) fn assemble(
    mut rows: Vec<xlsx::Row>,
    errors: Vec<String>,
    existing: &[Item],
    mut cover: impl FnMut(&xlsx::Row) -> Option<Vec<u8>>,
) -> Preview {
    let known: HashSet<_> = existing.iter().map(identity).collect();
    // 연결 대상이 중복으로 빠진 경우에도 임의로 기존 재고를 사용하지 않는다.
    rows.sort_by_key(|row| row.item.category == Category::Keyboard);
    let mut skipped = HashSet::new();
    let mut entries = Vec::with_capacity(rows.len());
    for row in rows {
        let skip = known.contains(&identity(&row.item))
            || row.links.iter().any(|(key, _)| skipped.contains(key));
        if skip {
            skipped.insert(row.key.clone());
        }
        let photo = cover(&row);
        entries.push(Entry { row, skip, photo });
    }
    Preview {
        rows: entries,
        errors,
    }
}
