//! KeyLab DB 영문 상세 페이지에서 복사한 본문과 HTML만 사용한다.
use crate::{
    model::{Category, Item},
    photo,
};
use reqwest::{blocking::Client, redirect::Policy};
use scraper::{Html, Selector};
use std::time::Duration;

const LIMIT: usize = 3 * 1024 * 1024;
const COPY_HINT: &str =
    "KeyLab DB 영문 상세 페이지 본문을 클릭하고 Ctrl+A, Ctrl+C로 복사해 주세요.";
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
    let source = html
        .lines()
        .take(12)
        .find_map(|line| line.strip_prefix("SourceURL:"))?;
    let url = reqwest::Url::parse(source.trim()).ok()?;
    if url.scheme() != "https"
        || !matches!(url.host_str(), Some("www.keylabdb.com" | "keylabdb.com"))
        || !url.path().contains("/switch/")
    {
        return None;
    }
    Some(html)
}

#[cfg(not(windows))]
pub fn clipboard_html(_: &str) -> Option<String> {
    None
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
    if !input.contains(['\n', '\r', '\t']) {
        return Err(COPY_HINT.into());
    }
    let html = clip.unwrap_or_default();
    let item = from_html(html).or_else(|_| from_text(input, None))?;
    Ok(finish(item, html, with_photo))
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
    fn parse_copy(text: &str) -> Result<Item, String> {
        import(text, None, false).map(|v| v.item)
    }
    #[test]
    fn refuses_link_without_clipboard_content() {
        assert!(
            import(
                "https://www.keylabdb.com/en/switch/ecee6160-e78c-4d17-a19a-9e8dc46bba14",
                None,
                true
            )
            .is_err()
        );
    }
    #[test]
    fn parses_copied_page() {
        let input = "Previous\nNext\nHMX\nHmx Reze\nStandard Profile Tactile 5\nSpecifications\nActuation Force\r\n35±2g\nBottom Out Force\t45±2g\nType\nTactile\nStem Material\nH2\nVendor Information\n4.2 USD";
        let item = parse_copy(input).unwrap();
        assert_eq!(
            (&*item.name, &*item.maker, &*item.variant, &*item.bottom_out),
            ("Hmx Reze", "HMX", "35±2", "45±2")
        );
        assert_eq!(item.subgroup, "Tactile");
        assert_eq!(item.price, None);
        assert!(item.matches("H2"));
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
}
