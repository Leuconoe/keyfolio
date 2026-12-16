pub const MOUNTS: &[&str] = &[
    "인티 마운트",
    "탑 마운트",
    "바텀 마운트",
    "샌드위치 마운트",
    "트레이 마운트",
    "가스켓 마운트",
    "마운트",
    "N/A",
    "리프 스프링",
    "lattice 블럭",
    "오링",
    "태드폴",
    "버거",
    "아이솔",
    "양말",
    "덤벨",
    "자켓",
    "포론",
    "테이프",
    "적층",
    "시카고볼트",
    "레이어",
    "스택",
    "그로멧",
    "키스냅",
    "실리콘",
];
pub const TUNING: &[&str] = &[
    "노폼",
    "풀폼(올폼)",
    "스위치 폼",
    "쇼트 방지 필름",
    "하우징 폼",
    "기보강 폼",
    "하부 실리콘",
    "휠납",
    "블로커",
    "N/A",
    "테이프",
    "범폰",
];
pub const PLATES: &[&str] = &[
    "무보강",
    "간이보강",
    "믹스보강",
    "섬보강",
    "알루미늄",
    "서스",
    "황동",
    "구리",
    "스틸",
    "PC",
    "PP",
    "POM",
    "PET",
    "아크릴",
    "PEI",
    "FR4",
    "카본",
    "3DP",
    "나무",
    "N/A",
    "PVC",
    "PEEK",
];

fn map_parts(value: &str, choices: &[&str], reverse: bool) -> String {
    value
        .split(',')
        .map(|part| {
            let key = part.trim();
            if reverse && let Some(choice) = choices.iter().find(|c| crate::i18n::tr(c) == key) {
                part.replacen(key, choice, 1)
            } else if !reverse && choices.contains(&key) {
                part.replacen(key, crate::i18n::tr(key), 1)
            } else {
                part.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

pub fn display(value: &str, choices: &[&str]) -> String {
    map_parts(value, choices, false)
}

pub fn from_display(value: &str, choices: &[&str]) -> String {
    map_parts(value, choices, true)
}

#[test]
fn localized_options_preserve_custom_text_and_storage() {
    use crate::i18n::Language;
    for (lang, _) in Language::ALL {
        lang.activate();
        for group in [MOUNTS, TUNING, PLATES] {
            let original = format!(" custom, {} , 내 옵션", group.join(", "));
            assert_eq!(from_display(&display(&original, group), group), original);
        }
    }
    Language::Korean.activate();
}

pub fn toggle(value: &mut String, choice: &str) {
    let mut selected: Vec<_> = value
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if selected.contains(&choice) {
        selected.retain(|s| *s != choice);
    } else {
        selected.retain(|s| {
            *s != "N/A"
                && choice != "N/A"
                && !matches!(
                    (*s, choice),
                    ("노폼", "풀폼(올폼)") | ("풀폼(올폼)", "노폼")
                )
        });
        selected.push(choice);
    }
    *value = selected.join(", ");
}
