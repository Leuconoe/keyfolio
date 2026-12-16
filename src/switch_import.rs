//! KeyLab DB의 개별 스위치 링크 또는 영어 상세 페이지에서 복사한 텍스트를 읽는다.
use crate::{
    model::{Category, Item},
    photo,
};
use reqwest::{blocking::Client, redirect::Policy};
use scraper::{Html, Selector};
use std::{io::Read, time::Duration};

const LIMIT: usize = 3 * 1024 * 1024;
const COPY_HINT: &str = "영문 상세 페이지 전체를 복사해 같은 칸에 붙여넣어 주세요.";
const BAD_LINK: &str =
    "KeyLab DB의 개별 스위치 링크가 필요합니다. 목록에서 제품을 열어 주소를 복사해 주세요.";

// 붙여넣은 쿼리, 추적 매개변수, 주소 조각은 요청이나 저장에 포함하지 않는다.
pub fn product_url(input: &str) -> Result<String, String> {
    let path = input
        .strip_prefix("https://www.keylabdb.com/")
        .or_else(|| input.strip_prefix("https://keylabdb.com/"))
        .ok_or(BAD_LINK)?;
    let mut parts = path
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .trim_end_matches('/')
        .split('/');
    let id = match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some("en" | "ja" | "ko"), Some("switch"), Some(id), None) => id,
        (Some("switch"), Some(id), None, None) => id,
        _ => return Err(BAD_LINK.into()),
    };
    if id.len() != 36
        || !id.bytes().enumerate().all(|(index, ch)| match index {
            8 | 13 | 18 | 23 => ch == b'-',
            _ => ch.is_ascii_hexdigit(),
        })
    {
        return Err(BAD_LINK.into());
    }
    Ok(format!("https://www.keylabdb.com/en/switch/{id}"))
}

/// 네트워크가 필요한 경우에도 사용자 요청당 제품 페이지 한 건만 조회한다.
/// GUI 스레드 외부에서 호출해야 한다.
pub struct Imported {
    pub item: Item,
    pub photo: Option<Vec<u8>>,
}

#[cfg(windows)]
pub fn clipboard_html(text: &str) -> Option<String> {
    use clipboard_win::{Clipboard, raw, register_format};
    let _lock = Clipboard::new_attempts(3).ok()?;
    let format = register_format("HTML Format")?.get();
    if raw::size(format)?.get() > LIMIT * 4 {
        return None;
    }
    let mut plain = Vec::new();
    raw::get_string(&mut plain).ok()?;
    if String::from_utf8(plain).ok()?.replace("\r\n", "\n").trim()
        != text.replace("\r\n", "\n").trim()
    {
        return None;
    }
    let mut html = Vec::new();
    raw::get_vec(format, &mut html).ok()?;
    let html = String::from_utf8_lossy(&html).into_owned();
    source(&html)?;
    Some(html)
}

#[cfg(not(windows))]
pub fn clipboard_html(_: &str) -> Option<String> {
    None
}

fn source(html: &str) -> Option<String> {
    html.lines()
        .take(12)
        .find_map(|line| product_url(line.strip_prefix("SourceURL:")?.trim()).ok())
}

fn client() -> Result<Client, String> {
    Client::builder()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(12))
        .connect_timeout(Duration::from_secs(5))
        .user_agent(concat!("Keyfolio/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| "연결을 준비할 수 없습니다.".into())
}

fn finish(item: Item, html: &str, with_photo: bool) -> Imported {
    let photo = if with_photo {
        photo::gallery(html).and_then(|url| photo::download(&client().ok()?, url).ok())
    } else {
        None
    };
    Imported { item, photo }
}

pub fn import(input: &str, clip: Option<&str>, with_photo: bool) -> Result<Imported, String> {
    let input = input.trim();
    if input.len() > LIMIT {
        return Err("입력 내용이 너무 큽니다.".into());
    }
    if input.contains(['\n', '\r']) {
        let html = clip.unwrap_or_default();
        let mut item = from_html(html).or_else(|_| from_text(input, None))?;
        if let Some(url) = input
            .lines()
            .next()
            .and_then(|line| product_url(line.trim()).ok())
            .or_else(|| source(html))
        {
            item.extra.push(("KeyLab DB".into(), url));
        }
        return Ok(finish(item, html, with_photo));
    }
    let url = product_url(input)?;
    let client = client()?;
    let response = client
        .get(&url)
        .send()
        .map_err(|_| format!("KeyLab DB 연결 실패. {COPY_HINT}"))?;
    if response.status().as_u16() == 429 {
        return Err("KeyLab DB가 직접 요청을 제한했습니다 (429). 제품 페이지 열기 → Ctrl+A, Ctrl+C → 복사한 페이지 가져오기를 눌러 주세요.".into());
    }
    if !response.status().is_success() {
        return Err(format!(
            "KeyLab DB 응답 오류 ({}). {COPY_HINT}",
            response.status().as_u16()
        ));
    }
    let mut html = String::new();
    response
        .take(LIMIT as u64 + 1)
        .read_to_string(&mut html)
        .map_err(|_| format!("응답을 읽을 수 없습니다. {COPY_HINT}"))?;
    if html.len() > LIMIT {
        return Err(format!("응답이 너무 큽니다. {COPY_HINT}"));
    }
    let mut item = from_html(&html)?;
    item.extra.push(("KeyLab DB".into(), url));
    Ok(finish(item, &html, with_photo))
}

fn from_html(html: &str) -> Result<Item, String> {
    let page = Html::parse_document(html);
    let first = |tag: &str| page.select(&Selector::parse(tag).unwrap()).next();
    let title = first("h1").ok_or(COPY_HINT)?.text().collect::<String>();
    let root = first("main").or_else(|| first("body")).ok_or(COPY_HINT)?;
    // dt/dd 안의 단위와 허용 오차가 다른 태그에 있을 수 있으므로 한 행으로 읽는다.
    let mut rows = Vec::new();
    for element in root.select(&Selector::parse("dt,dd").unwrap()) {
        rows.push(element.text().collect::<String>());
    }
    let text = root.text().collect::<Vec<_>>().join("\n");
    let mut item = from_text(&text, Some(title.trim())).or_else(|_| {
        from_text(
            &format!(
                "{title}\nStandard Profile\nSpecifications\n{}",
                rows.join("\n")
            ),
            Some(title.trim()),
        )
    })?;
    if !rows.is_empty() {
        let pairs = rows.iter().map(|s| s.trim()).collect::<Vec<_>>();
        read_specs(&mut item, &pairs);
    }
    Ok(item)
}

fn from_text(text: &str, title: Option<&str>) -> Result<Item, String> {
    let lines: Vec<_> = text
        .split(['\n', '\r', '\t'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let specs = lines
        .iter()
        .position(|s| {
            matches!(
                *s,
                "Specifications" | "Physical Specifications" | "Profile Information"
            )
        })
        .ok_or(COPY_HINT)?;
    let heading = &lines[..specs];
    let index = title
        .and_then(|t| heading.iter().rposition(|&s| s == t))
        .or_else(|| {
            heading
                .iter()
                .position(|s| s.starts_with("Standard Profile") || s.starts_with("Low Profile"))
                .and_then(|i| i.checked_sub(1))
        })
        .or_else(|| {
            heading
                .iter()
                .rposition(|s| s.ends_with("Next"))
                .map(|i| i + 2)
        })
        .ok_or(COPY_HINT)?;
    let mut item = Item::new(Category::Switch);
    item.name = title
        .or_else(|| heading.get(index).copied())
        .ok_or(COPY_HINT)?
        .into();
    item.maker = index
        .checked_sub(1)
        .and_then(|prev| heading.get(prev))
        .copied()
        .unwrap_or_default()
        .into();
    if item.maker.ends_with("Next") {
        item.maker.clear();
    }
    if item.name.is_empty() || item.name.len() > 240 || item.maker.len() > 160 {
        return Err(COPY_HINT.into());
    }
    let end = lines[specs..]
        .iter()
        .position(|s| {
            matches!(
                *s,
                "Vendor Information" | "Featured in blog" | "Related Switches" | "Reviews"
            )
        })
        .map_or(lines.len(), |i| i + specs);
    read_specs(&mut item, &lines[specs..end]);
    if item.spec.is_empty() && item.variant.is_empty() && item.bottom_out.is_empty() {
        return Err(COPY_HINT.into());
    }
    Ok(item)
}

fn read_specs(item: &mut Item, lines: &[&str]) {
    let field = |key: &str| {
        lines
            .windows(2)
            .find(|pair| pair[0].eq_ignore_ascii_case(key))
            .map(|pair| pair[1])
            .filter(|v| v.len() < 256 && !matches!(*v, "-" | "—" | "N/A"))
    };
    let pressure = |v: &str| {
        v.trim_end_matches("gf")
            .trim_end_matches('g')
            .trim()
            .to_string()
    };
    if let Some(kind) = field("Type") {
        item.subgroup = kind.into();
        item.spec = kind.into();
    }
    if let Some(force) = field("Actuation Force") {
        item.variant = pressure(force);
    }
    if let Some(force) = field("Bottom Out Force") {
        item.bottom_out = pressure(force);
    }
    for (key, label) in [
        ("Tactile Force", "택타일 압력"),
        ("Pre-travel", "입력 지점"),
        ("Total Travel", "총 이동 거리"),
        ("Stem Material", "스템 재질"),
        ("Top Housing Material", "상부 하우징 재질"),
        ("Bottom Housing Material", "하부 하우징 재질"),
        ("Factory Lubed", "공장 윤활"),
        ("Spring", "스프링"),
        ("LED Support", "LED 지원"),
        ("Designer", "디자이너"),
        ("Profile", "프로파일"),
        ("Silent", "저소음"),
        ("Pin Count", "핀 수"),
        ("Sensing Type", "감지 방식"),
        ("Rapid Trigger", "래피드 트리거"),
    ] {
        if let Some(value) = field(key) {
            if let Some((_, v)) = item.extra.iter_mut().find(|(name, _)| name == label) {
                *v = value.into();
            } else {
                item.extra.push((label.into(), value.into()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fetch(text: &str) -> Result<Item, String> {
        import(text, None, false).map(|v| v.item)
    }
    const REZE: &str = "https://www.keylabdb.com/en/switch/ecee6160-e78c-4d17-a19a-9e8dc46bba14";
    #[test]
    fn accepts_only_product_links() {
        assert_eq!(
            product_url(&format!("{REZE}/?tracking=1#id")).unwrap(),
            REZE
        );
        for input in [
            "http://www.keylabdb.com/en/switch/foo",
            "https://www.keylabdb.com/en/switches",
            "https://www.keylabdb.com@bad.example/en/switch/foo",
            "https://www.keylabdb.com/en/switch/../",
        ] {
            assert!(product_url(input).is_err());
        }
        assert!(product_url(&REZE.replace("keylabdb.com", "keylabdb.com.example")).is_err());
    }
    #[test]
    fn parses_copied_page() {
        let input = "Previous\nNext\nHMX\nHmx Reze\nStandard Profile Tactile 5\nSpecifications\nActuation Force\r\n35±2g\nBottom Out Force\t45±2g\nType\nTactile\nStem Material\nH2\nVendor Information\n4.2 USD";
        let item = fetch(input).unwrap();
        assert_eq!(
            (&*item.name, &*item.maker, &*item.variant, &*item.bottom_out),
            ("Hmx Reze", "HMX", "35±2", "45±2")
        );
        assert_eq!(item.subgroup, "Tactile");
        assert_eq!(item.price, None);
        assert!(item.matches("H2"));
        let with_source = fetch(&format!("{REZE}?x=1\n{input}")).unwrap();
        assert!(with_source.extra.iter().any(|(_, v)| v == REZE));
    }
    #[test]
    fn parses_html_and_missing_force() {
        let item=from_html("<main><div>Cherry</div><h1>Cherry MX Brown</h1><h2>Specifications</h2><dl><dt>Actuation Force</dt><dd>55<span>g</span></dd><dt>Type</dt><dd><a>Tactile</a></dd></dl></main>").unwrap();
        assert_eq!(item.maker, "Cherry");
        assert_eq!(item.variant, "55");
        assert!(item.bottom_out.is_empty());
        assert_eq!(item.spec, "Tactile");
        assert!(from_html("<h1>Verification required</h1>").is_err());
    }
    #[test]
    #[ignore = "사용자가 요청한 실제 HTTP 연결을 수동으로 검사"]
    fn live_keylab() {
        let item = fetch(REZE).unwrap();
        assert!(item.name.contains("Reze"));
        assert!(item.variant.starts_with("35"));
    }
}
