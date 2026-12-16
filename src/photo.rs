use image::{DynamicImage, ImageFormat, ImageReader, RgbaImage};
use reqwest::{Url, blocking::Client};
use scraper::{Html, Selector};
use std::io::{Cursor, Read};

pub fn encode(img: DynamicImage) -> Result<Vec<u8>, String> {
    let img = if img.width() > 1280 || img.height() > 1280 {
        img.thumbnail(1280, 1280)
    } else {
        img
    };
    let mut bytes = Cursor::new(Vec::new());
    img.write_to(&mut bytes, ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(bytes.into_inner())
}

pub fn pasted(img: &eframe::egui::ColorImage) -> Result<Vec<u8>, String> {
    let pixels = img
        .pixels()
        .iter()
        .flat_map(|p| p.to_srgba_unmultiplied())
        .collect();
    let image = RgbaImage::from_raw(img.width() as u32, img.height() as u32, pixels)
        .ok_or("사진 형식을 확인해 주세요.")?;
    encode(DynamicImage::ImageRgba8(image))
}

pub fn clipboard() -> Result<Vec<u8>, String> {
    let data = arboard::Clipboard::new()
        .and_then(|mut cb| cb.get_image())
        .map_err(|_| "클립보드에 사진이 없습니다. 브라우저에서 이미지 복사를 선택해 주세요.")?;
    let image = RgbaImage::from_raw(
        data.width as u32,
        data.height as u32,
        data.bytes.into_owned(),
    )
    .ok_or("사진 형식을 확인해 주세요.")?;
    encode(DynamicImage::ImageRgba8(image))
}

// 제품 사진만 허용하고 본문에 포함된 임의의 URL은 방문하지 않는다.
fn gallery_url(src: &str) -> Option<Url> {
    let mut url = Url::parse("https://www.keylabdb.com/")
        .ok()?
        .join(src)
        .ok()?;
    if url.path() == "/_next/image" && url.host_str() == Some("www.keylabdb.com") {
        let raw = url.query_pairs().find(|(k, _)| k == "url")?.1.into_owned();
        url = Url::parse(&raw).ok()?;
    }
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }
    match url.host_str()? {
        "cdn.shopify.com" if url.path().starts_with("/s/files/") => {}
        "unikeyboards.com"
        | "www.unikeyboards.com"
        | "divinikey.com"
        | "kineticlabs.com"
        | "www.keebsforall.com"
        | "geon.works"
        | "www.switchkeys.com.au"
        | "milktooth.com"
        | "www.milktooth.com"
            if url.path().starts_with("/cdn/shop/") => {}
        _ => return None,
    }
    url.set_fragment(None);
    url.set_query(None);
    Some(url)
}

pub fn gallery(html: &str) -> Option<Url> {
    let page = Html::parse_fragment(html);
    let images = Selector::parse("img[alt]").unwrap();
    page.select(&images)
        .filter(|img| {
            img.attr("alt")
                .is_some_and(|s| s.to_lowercase().starts_with("switch image"))
        })
        .find_map(|img| gallery_url(img.attr("src")?))
}

pub fn download(client: &Client, url: Url) -> Result<Vec<u8>, String> {
    const MAX: u64 = 12 * 1024 * 1024;
    let res = client.get(url).send().map_err(|e| e.to_string())?;
    if !res.status().is_success() || res.content_length().is_some_and(|len| len > MAX) {
        return Err("사진 다운로드 실패".into());
    }
    let mut data = Vec::new();
    res.take(MAX + 1)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    if data.len() as u64 > MAX {
        return Err("사진 용량 초과".into());
    }
    encode_file(data, false)
}

pub fn report_file(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let mut data = Vec::new();
    std::fs::File::open(path)
        .map_err(|e| e.to_string())?
        .take(12 * 1024 * 1024 + 1)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    if data.len() > 12 * 1024 * 1024 {
        return Err("사진 용량 초과".into());
    }
    encode_file(data, true)
}

fn encode_file(data: Vec<u8>, rgba: bool) -> Result<Vec<u8>, String> {
    let mut decoder = ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    decoder.limits(limits);
    let img = decoder.decode().map_err(|e| e.to_string())?;
    if rgba {
        encode(DynamicImage::ImageRgba8(img.into_rgba8()))
    } else {
        encode(img)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_product_photos() {
        let html = r#"<img alt="profile" src="https://cdn.shopify.com/s/files/else.png"><img alt="Switch image" src="https://unikeyboards.com/cdn/shop/files/519_..png?v=1781115613">"#;
        assert_eq!(
            gallery(html).unwrap().as_str(),
            "https://unikeyboards.com/cdn/shop/files/519_..png"
        );
        assert!(gallery_url("https://other.example/cdn/shop/a.png").is_none());
        assert!(gallery_url("http://unikeyboards.com/cdn/shop/a.png").is_none());
    }
    #[test]
    fn paste_resizes() {
        let img = eframe::egui::ColorImage::filled([1600, 800], eframe::egui::Color32::RED);
        let result = image::load_from_memory(&pasted(&img).unwrap()).unwrap();
        assert_eq!((result.width(), result.height()), (1280, 640));
    }
}
