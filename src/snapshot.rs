//! PNG에 표시한 키보드 한 대와 장착한 수량만 복원한다.
use crate::{
    model::{Category, Item},
    sheet_plan::{self, Preview},
    xlsx,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::io::Cursor;

pub const MAX_SIZE: usize = 32 * 1024 * 1024;
const INVALID: &str =
    "Keyfolio 스냅샷 정보를 읽을 수 없습니다. EXIF가 유지된 원본 PNG를 선택하세요.";
const PREFIX: &[u8] = b"Keyfolio.snapshot.v1:";
// TIFF little endian, IFD0에 ImageDescription (0x010E, ASCII) 하나만 기록한다.
// 원본 카메라의 GPS, 날짜 등은 복사하지 않는다.
const HEADER: &[u8] = b"II\x2a\0\x08\0\0\0\x01\0\x0e\x01\x02\0";
const OFFSET: &[u8] = b"\x1a\0\0\0\0\0\0\0";

#[derive(serde::Serialize, serde::Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Build {
    pub name: String,
    pub maker: String,
    pub layout: String,
    pub housing: String,
    pub color: String,
    pub mount: String,
    pub tuning: String,
    pub plate: String,
    pub switch: String,
    pub keycaps: String,
    pub parts: Vec<(Category, String, i64)>,
    pub photo_height: u32,
}

#[cfg(not(target_arch = "wasm32"))]
impl Build {
    pub fn exif(&self) -> Result<Vec<u8>, String> {
        let data = STANDARD.encode(serde_json::to_vec(self).map_err(|_| INVALID)?);
        let len = PREFIX.len() + data.len() + 1;
        if len > 64 * 1024 {
            return Err("공유할 항목을 줄여 주세요.".into());
        }
        Ok([
            HEADER,
            &(len as u32).to_le_bytes(),
            OFFSET,
            PREFIX,
            data.as_bytes(),
            &[0],
        ]
        .concat())
    }
}

// Keyfolio가 직접 만든 단일 태그만 해석한다. 외부 EXIF 오프셋을 따라가지 않는다.
fn parse(exif: &[u8]) -> Option<Build> {
    let bytes = exif.strip_prefix(HEADER)?;
    let length = u32::from_le_bytes(bytes.get(..4)?.try_into().ok()?) as usize;
    let description = bytes[4..].strip_prefix(OFFSET)?;
    if length != description.len() || length > 64 * 1024 {
        return None;
    }
    let encoded = description.strip_prefix(PREFIX)?.strip_suffix(&[0])?;
    serde_json::from_slice(&STANDARD.decode(encoded).ok()?).ok()
}

pub fn open(bytes: &[u8], existing: &[Item]) -> Result<Preview, String> {
    if bytes.len() > MAX_SIZE {
        return Err("32 MiB 이하의 PNG 파일을 선택해 주세요.".into());
    }
    read(bytes, existing).ok_or_else(|| INVALID.into())
}

fn read(bytes: &[u8], existing: &[Item]) -> Option<Preview> {
    let mut decoder = png::Decoder::new_with_limits(
        Cursor::new(bytes),
        png::Limits {
            bytes: 48 * 1024 * 1024,
        },
    );
    decoder.set_ignore_text_chunk(true);
    let mut reader = decoder.read_info().ok()?;
    let info = reader.info();
    let build = parse(info.exif_metadata.as_deref()?)?;
    let top = build.photo_height;
    if info.width != 1200
        || top > 3600
        || info.height <= top
        || info.height - top > 3600
        || info.animation_control.is_some()
        || info.bit_depth != png::BitDepth::Eight
        || info.color_type != png::ColorType::Rgba
    {
        return None;
    }
    let mut pixels = vec![0; reader.output_buffer_size()?];
    reader.next_frame(&mut pixels).ok()?;
    reader.finish().ok()?;
    // 사진 아래의 사양과 서명은 대표 사진에 다시 들어가지 않는다.
    let mut photo = None;
    if top > 0 {
        let mut cover = vec![];
        let mut encoder = png::Encoder::new(&mut cover, 1200, top);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_compression(png::Compression::Fast);
        encoder
            .write_header()
            .ok()?
            .write_image_data(&pixels[..1200 * top as usize * 4])
            .ok()?;
        photo = Some(cover);
    }
    let mut board = Item::new(Category::Keyboard);
    board.name = build.name;
    board.maker = build.maker;
    board.spec = build.layout;
    board.variant = build.housing;
    board.color = build.color;
    board.mount = build.mount;
    board.tuning = build.tuning;
    board.plate = build.plate;
    board.switch_name = build.switch;
    board.keycaps = build.keycaps;
    let mut plan = xlsx::Plan::default();
    let mut links = vec![];
    for (category, name, quantity) in build.parts {
        let mut item = Item::new(category);
        item.name = name;
        item.quantity = quantity;
        let key = links.len().to_string();
        links.push((key.clone(), quantity));
        plan.rows.push(xlsx::Row {
            key,
            item,
            ..Default::default()
        });
    }
    plan.rows.push(xlsx::Row {
        key: "board".into(),
        item: board,
        links,
        ..Default::default()
    });
    xlsx::validate(&mut plan);
    if !plan.errors.is_empty() {
        return None;
    }
    let mut preview = sheet_plan::assemble(plan.rows, vec![], existing, |row| {
        if row.key == "board" {
            photo.take()
        } else {
            None
        }
    });
    // 스냅샷은 한 빌드 단위로 추가한다. 중복 키보드의 부품만 남는 것을 막는다.
    if preview.rows.iter().any(|entry| entry.skip) {
        for entry in &mut preview.rows {
            entry.skip = true;
        }
    }
    Some(preview)
}
