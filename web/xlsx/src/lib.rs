//! 가져오기와 공유 작업이 끝나면 Web Worker와 함께 해제한다.
#[allow(dead_code)]
#[path = "../../../src/model.rs"]
mod model;
#[path = "../../../src/share_format.rs"]
mod share_format;
#[path = "../../../src/sheet_photos.rs"]
mod sheet_photos;
#[path = "../../../src/sheet_plan.rs"]
mod sheet_plan;
#[path = "../../../src/snapshot.rs"]
mod snapshot;
#[path = "../../../src/xlsx.rs"]
mod xlsx;
use std::cell::RefCell;
use wasm_bindgen::prelude::*;

thread_local! { static PHOTOS: RefCell<Vec<Option<Vec<u8>>>> = const {RefCell::new(Vec::new())}; }

#[wasm_bindgen]
pub fn preview(file: &[u8], existing: &str) -> Result<String, String> {
    let items = serde_json::from_str::<Vec<model::Item>>(existing)
        .map_err(|_| "기존 품목을 읽을 수 없습니다.".to_string())?;
    serialize(sheet_plan::read(file, &items)?)
}

#[wasm_bindgen]
pub fn share_encode(json: &str) -> Result<String, String> {
    share_format::encode(serde_json::from_str(json).map_err(|_| share_format::INVALID)?)
}

#[wasm_bindgen]
pub fn share_decode(text: &str, existing: &str) -> Result<String, String> {
    let items =
        serde_json::from_str::<Vec<model::Item>>(existing).map_err(|_| share_format::INVALID)?;
    serialize(share_format::decode(text, &items)?)
}

#[wasm_bindgen]
pub fn snapshot_decode(file: &[u8], existing: &str) -> Result<String, String> {
    let items =
        serde_json::from_str::<Vec<model::Item>>(existing).map_err(|_| share_format::INVALID)?;
    serialize(snapshot::open(file, &items)?)
}

fn serialize(mut data: sheet_plan::Preview) -> Result<String, String> {
    PHOTOS
        .with_borrow_mut(|photos| *photos = data.rows.iter_mut().map(|e| e.photo.take()).collect());
    serde_json::to_string(&data).map_err(|e| e.to_string())
}

// 사진을 JSON 숫자 배열로 풀지 않고 Uint8Array로 한 장씩 전달한다.
#[wasm_bindgen]
pub fn photo(index: usize) -> Option<Vec<u8>> {
    PHOTOS.with_borrow_mut(|photos| photos.get_mut(index)?.take())
}
