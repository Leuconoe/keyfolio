//! Excel 그림은 셀 값이 아니라 시트 → 그리기 → 이미지 관계로 저장된다.
use quick_xml::{
    Reader, XmlVersion,
    events::{BytesStart, Event},
};
use std::{
    collections::{HashMap, HashSet},
    io::{Cursor, Read},
};
use zip::ZipArchive;

type Key = (String, u32);
type Photos = HashMap<Key, Vec<u8>>;
type Links = HashMap<String, String>;
const INVALID: &str = "엑셀 사진 연결 정보를 읽을 수 없습니다.";
const TOO_LARGE: &str = "엑셀 사진과 연결 정보가 너무 큽니다. 파일을 나누어 주세요.";
const MIB: u64 = 1024 * 1024;

struct Book<'a> {
    zip: ZipArchive<Cursor<&'a [u8]>>,
    remaining: u64,
}

impl Book<'_> {
    fn read(&mut self, path: &str, limit: u64) -> Result<Vec<u8>, String> {
        let file = self.zip.by_name(path).map_err(|_| INVALID)?;
        let max = self.remaining.min(limit);
        if file.size() > max {
            return Err(TOO_LARGE.into());
        }
        let mut bytes = Vec::with_capacity(file.size() as usize);
        file.take(max + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| INVALID)?;
        if bytes.len() as u64 > max {
            return Err(TOO_LARGE.into());
        }
        self.remaining -= bytes.len() as u64;
        Ok(bytes)
    }

    fn links(&mut self, parent: &str, kind: &str) -> Result<Links, String> {
        let (dir, name) = parent.rsplit_once('/').ok_or(INVALID)?;
        let path = format!("{dir}/_rels/{name}.rels");
        let mut result = Links::new();
        if self.zip.index_for_name(&path).is_none() {
            return Ok(result);
        }
        let xml = self.read(&path, 8 * MIB)?;
        for node in tags(&xml, "Relationship")? {
            if attr(&node, "TargetMode").is_some_and(|mode| !mode.eq_ignore_ascii_case("Internal"))
                || !attr(&node, "Type").is_some_and(|ty| ty.rsplit('/').next() == Some(kind))
            {
                continue;
            }
            if let Some(id) = attr(&node, "Id")
                && let Some(target) = attr(&node, "Target")
                && let Some(part) = resolve(dir, &target)
            {
                result.insert(id, part);
            }
        }
        Ok(result)
    }
}

// ZIP 내부의 POSIX 경로만 해석한다. 파일 시스템과 네트워크를 사용하지 않는다.
fn resolve(dir: &str, target: &str) -> Option<String> {
    if target.starts_with("//") || target.contains([':', '\\']) || target.len() > 1024 {
        return None;
    }
    let mut path = if target.starts_with('/') {
        Vec::new()
    } else {
        dir.split('/').collect()
    };
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                path.pop()?;
            }
            s => path.push(s),
        }
    }
    (path.first() == Some(&"xl")).then(|| path.join("/"))
}

fn attr(node: &BytesStart<'_>, name: &str) -> Option<String> {
    node.attributes()
        .flatten()
        .find(|a| a.key.local_name().as_ref() == name)?
        .normalized_value(XmlVersion::Implicit1_0)
        .ok()
        .map(|s| s.into_owned())
}

fn tags<'a>(xml: &'a [u8], tag: &str) -> Result<Vec<BytesStart<'a>>, String> {
    let mut reader = Reader::from_reader(xml);
    let mut matches = Vec::new();
    loop {
        match reader.read_event().map_err(|_| INVALID)? {
            Event::Start(node) | Event::Empty(node) if node.local_name().as_ref() == tag => {
                if matches.len() >= 100_000 {
                    return Err(TOO_LARGE.into());
                }
                matches.push(node);
            }
            Event::Eof => return Ok(matches),
            _ => {}
        }
    }
}

// twoCellAnchor의 to는 그림의 오른쪽 아래 끝이다. 시작 행만 품목과 연결한다.
fn anchors(xml: &[u8]) -> Result<Vec<(u32, String)>, String> {
    let mut reader = Reader::from_reader(xml);
    let mut anchors = Vec::new();
    let mut active = false;
    let mut from = false;
    let mut row = None;
    loop {
        match reader.read_event().map_err(|_| INVALID)? {
            Event::Start(node) | Event::Empty(node) => match node.local_name().as_ref() {
                "oneCellAnchor" | "twoCellAnchor" => {
                    active = true;
                    row = None;
                }
                "from" if active => from = true,
                "row" if from => {
                    if let Event::Text(value) = reader.read_event().map_err(|_| INVALID)? {
                        row = value
                            .trim()
                            .parse::<u32>()
                            .ok()
                            .and_then(|n| n.checked_add(1));
                    }
                }
                "blip" if active => {
                    if let (Some(n), Some(id)) = (row, attr(&node, "embed")) {
                        if anchors.len() >= 100_000 {
                            return Err(TOO_LARGE.into());
                        }
                        anchors.push((n, id));
                    }
                }
                _ => {}
            },
            Event::End(node) => match node.local_name().as_ref() {
                "from" => from = false,
                "oneCellAnchor" | "twoCellAnchor" => {
                    active = false;
                    from = false;
                }
                _ => {}
            },
            Event::Eof => return Ok(anchors),
            _ => {}
        }
    }
}

pub fn extract(bytes: &[u8], wanted: &HashSet<Key>) -> Result<Photos, String> {
    let mut photos = Photos::new();
    if wanted.is_empty() {
        return Ok(photos);
    }
    let mut book = Book {
        zip: ZipArchive::new(Cursor::new(bytes)).map_err(|_| INVALID)?,
        remaining: 100 * MIB,
    };
    let sheets: HashSet<_> = wanted.iter().map(|(name, _)| name.as_str()).collect();
    let workbook = "xl/workbook.xml";
    let sheet_paths = book.links(workbook, "worksheet")?;
    let xml = book.read(workbook, 8 * MIB)?;
    for sheet in tags(&xml, "sheet")? {
        let Some(name) = attr(&sheet, "name") else {
            continue;
        };
        if !sheets.contains(name.as_str()) {
            continue;
        }
        let Some(path) = attr(&sheet, "id").and_then(|id| sheet_paths.get(&id)) else {
            continue;
        };
        let drawings = book.links(path, "drawing")?;
        if drawings.is_empty() {
            continue;
        }
        let sheet_xml = book.read(path, 64 * MIB)?;
        for node in tags(&sheet_xml, "drawing")? {
            let Some(drawing) = attr(&node, "id").and_then(|id| drawings.get(&id)) else {
                continue;
            };
            let images = book.links(drawing, "image")?;
            for (row, id) in anchors(&book.read(drawing, 32 * MIB)?)? {
                let key = (name.clone(), row);
                if !wanted.contains(&key) || photos.contains_key(&key) {
                    continue;
                }
                let Some(path) = images.get(&id) else {
                    continue;
                };
                if !path.starts_with("xl/media/") || book.zip.index_for_name(path).is_none() {
                    continue;
                }
                let data = book.read(path, 16 * MIB)?;
                if data.starts_with(b"\x89PNG\r\n\x1a\n")
                    || data.starts_with(&[0xff, 0xd8, 0xff])
                    || (data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP"))
                {
                    photos.insert(key, data);
                }
            }
        }
    }
    Ok(photos)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_start_row_and_embedded_picture_are_used() {
        let xml = br#"<xdr:wsDr>
          <xdr:twoCellAnchor>
            <xdr:from><xdr:row>2</xdr:row></xdr:from>
            <xdr:to><xdr:row>4</xdr:row></xdr:to>
            <xdr:pic><a:blip r:embed="rId1"/></xdr:pic>
          </xdr:twoCellAnchor>
          <oneCellAnchor>
            <from><row>7</row></from><pic><blip r:link="rId2"/></pic>
          </oneCellAnchor>
          <oneCellAnchor>
            <from><row>8</row></from><pic><blip r:embed="rId3"/></pic>
          </oneCellAnchor>
        </xdr:wsDr>"#;
        assert_eq!(
            anchors(xml).unwrap(),
            vec![(3, "rId1".into()), (9, "rId3".into())]
        );
    }

    #[test]
    fn relationships_only_resolve_inside_the_workbook() {
        for target in ["../media/a.png", "/xl/media/a.png"] {
            assert_eq!(
                resolve("xl/drawings", target).as_deref(),
                Some("xl/media/a.png")
            );
        }
        for target in [
            "https://example.org/a.png",
            "//server/a.png",
            "../../../xl/media/a.png",
        ] {
            assert!(resolve("xl/drawings", target).is_none());
        }
    }
}
