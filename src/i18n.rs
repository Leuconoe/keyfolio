//! UI text only. Never use translated labels as database keys or item values.
use serde::{Deserialize, Serialize};
use std::{borrow::Cow, cell::Cell, collections::HashMap, sync::LazyLock};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    #[serde(rename = "en")]
    English,
    #[serde(rename = "zh-Hans")]
    Simplified,
    #[serde(rename = "zh-Hant")]
    Traditional,
    #[serde(rename = "pt")]
    Portuguese,
    #[default]
    #[serde(rename = "ko", other)]
    Korean,
}

impl Language {
    pub const ALL: [(Self, &'static str); 5] = [
        (Self::Korean, "한국어"),
        (Self::English, "English"),
        (Self::Simplified, "简体中文"),
        (Self::Traditional, "繁體中文"),
        (Self::Portuguese, "Português"),
    ];

    fn column(self) -> usize {
        match self {
            Self::Korean => 0,
            Self::English => 1,
            Self::Simplified => 2,
            Self::Traditional => 3,
            Self::Portuguese => 4,
        }
    }

    pub fn activate(self) {
        CURRENT.set(self);
    }
}

thread_local! {
    static CURRENT: Cell<Language> = const { Cell::new(Language::Korean) };
}

const FILES: &[&str] = &[
    include_str!("../locales/app.txt"),
    include_str!("../locales/options.txt"),
    include_str!("../locales/import.txt"),
    include_str!("../locales/editor.txt"),
    include_str!("../locales/report.txt"),
    include_str!("../locales/transfer.txt"),
    include_str!("../locales/drive.txt"),
    include_str!("../locales/update.txt"),
];

fn platform_label(label: &str) -> Cow<'_, str> {
    if cfg!(target_os = "macos") && label.contains("Ctrl+") {
        Cow::Owned(label.replace("Ctrl+", "Cmd+"))
    } else {
        Cow::Borrowed(label)
    }
}

// 번역 키는 그대로 두고 표시되는 단축키만 플랫폼에 맞춘다.
static CATALOG: LazyLock<HashMap<&str, Vec<Cow<'static, str>>>> = LazyLock::new(|| {
    FILES
        .iter()
        .flat_map(|file| file.lines())
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let key = line.split('|').next().unwrap();
            (key, line.split('|').map(platform_label).collect())
        })
        .collect()
});

pub fn tr(source: &str) -> &str {
    let lang = CURRENT.get();
    if lang == Language::Korean && !cfg!(target_os = "macos") {
        return source;
    }
    CATALOG
        .get(source)
        .and_then(|row| row.get(lang.column()))
        .map(Cow::as_ref)
        .filter(|s| !s.is_empty())
        .unwrap_or(source)
}

pub fn count(n: usize) -> String {
    match (CURRENT.get(), n) {
        (Language::English, n) if n != 1 => format!("{n} items"),
        (Language::Portuguese, n) if n != 1 => format!("{n} itens"),
        _ => tr("{n}개 품목").replace("{n}", &n.to_string()),
    }
}

pub fn stock(total: i64, left: i64) -> String {
    tr("총 보유 {total}개 · 장착 {used}개 · 잔여 {left}개")
        .replace("{total}", &total.to_string())
        .replace("{used}", &(total - left).to_string())
        .replace("{left}", &left.to_string())
}

// Use local system fonts for Chinese without redistributing proprietary font files.
pub fn chinese_font() -> Option<&'static [u8]> {
    fn read(dir: &std::path::Path, names: &[&str]) -> Option<Vec<u8>> {
        names.iter().find_map(|name| {
            let bytes = std::fs::read(dir.join(name)).ok()?;
            ab_glyph::FontRef::try_from_slice(&bytes).ok()?;
            Some(bytes)
        })
    }
    #[cfg(target_os = "macos")]
    {
        static CJK: LazyLock<Option<Vec<u8>>> = LazyLock::new(|| {
            read(
                std::path::Path::new("/System/Library/Fonts"),
                &[
                    "PingFang.ttc",
                    "STHeiti Medium.ttc",
                    "STHeiti Light.ttc",
                    "Supplemental/Songti.ttc",
                ],
            )
        });
        CJK.as_deref()
    }
    #[cfg(not(target_os = "macos"))]
    {
        fn windows_font(names: &[&str]) -> Option<Vec<u8>> {
            let dir = std::path::PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts");
            read(&dir, names)
        }
        static SC: LazyLock<Option<Vec<u8>>> =
            LazyLock::new(|| windows_font(&["msyh.ttc", "simsun.ttc", "msjh.ttc"]));
        static TC: LazyLock<Option<Vec<u8>>> =
            LazyLock::new(|| windows_font(&["msjh.ttc", "msyh.ttc", "simsun.ttc"]));
        if CURRENT.get() == Language::Traditional {
            TC.as_deref()
        } else {
            SC.as_deref()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn localized_shortcuts_use_the_platform_modifier() {
        for (lang, _) in Language::ALL {
            lang.activate();
            let label = tr("사진 붙여넣기  Ctrl+V");
            assert!(label.contains(if cfg!(target_os = "macos") {
                "Cmd+V"
            } else {
                "Ctrl+V"
            }));
        }
        Language::Korean.activate();
    }

    #[test]
    fn catalogs_are_complete() {
        let mut keys = std::collections::HashSet::new();
        for line in FILES
            .iter()
            .flat_map(|file| file.lines())
            .filter(|line| !line.is_empty())
        {
            let cols: Vec<_> = line.split('|').collect();
            assert_eq!(cols.len(), Language::ALL.len(), "{line}");
            assert!(keys.insert(cols[0]), "duplicate {}", cols[0]);
            for col in &cols {
                assert!(!col.is_empty(), "{line}");
                let variables = |text: &str| {
                    let mut names: Vec<_> = text
                        .split('{')
                        .skip(1)
                        .filter_map(|s| s.split_once('}'))
                        .map(|(k, _)| k.to_owned())
                        .collect();
                    names.sort();
                    names
                };
                assert_eq!(variables(col), variables(cols[0]), "{line}");
            }
        }
    }

    #[test]
    fn language_round_trip_and_fallback() {
        for (lang, _) in Language::ALL {
            lang.activate();
            let json = serde_json::to_string(&lang).unwrap();
            assert_eq!(lang, serde_json::from_str(&json).unwrap());
            assert_eq!(tr("unknown"), "unknown");
            if lang != Language::Korean {
                assert_ne!(tr("설정"), "설정");
            }
        }
        Language::Korean.activate();
        assert_eq!(
            serde_json::from_str::<Language>(r#""de""#).unwrap(),
            Language::Korean
        );
    }
}
