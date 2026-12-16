use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Category {
    #[default]
    Keyboard,
    Switch,
    Artisan,
    Keycaps,
    Accessory,
}

impl Category {
    pub const ALL: [Self; 5] = [
        Self::Keyboard,
        Self::Switch,
        Self::Keycaps,
        Self::Artisan,
        Self::Accessory,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Keyboard => "키보드",
            Self::Switch => "스위치",
            Self::Artisan => "아티산",
            Self::Keycaps => "키캡 세트",
            Self::Accessory => "액세서리·비품",
        }
    }

    pub fn fields(self) -> (&'static str, &'static str) {
        match self {
            Self::Keyboard => ("배열", "하우징"),
            Self::Switch => ("타입 / 윤활", "작동압 (gf)"),
            Self::Artisan => ("조형 (Sculpt)", "컬러웨이"),
            Self::Keycaps => ("프로파일", "재질"),
            Self::Accessory => ("종류", "규격 / 색상"),
        }
    }
}

pub const MODES: [&str; 3] = ["유선", "2.4G 동글", "블루투스"];

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    #[serde(skip)]
    pub id: Option<i64>,
    #[serde(skip)]
    pub gallery: Vec<Vec<u8>>,
    pub custom: bool,
    pub subgroup: String,
    pub extra: Vec<(String, String)>,
    pub modes: [bool; 3],
    pub keycaps: String,
    pub switch_name: String,
    // 이름만 기록했던 키보드는 수량을 확인하기 전까지 실제 장착 재고와 구분한다.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending_switch_id: Option<i64>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub manual_batch: bool,
    #[serde(skip)]
    pub manual_count: i64,
    #[serde(skip)]
    pub pending_boards: std::collections::BTreeSet<i64>,
    pub color: String,
    #[serde(skip)]
    pub cap_links: std::collections::BTreeSet<i64>,
    pub category: Category,
    pub name: String,
    pub maker: String,
    pub spec: String,
    pub variant: String,
    pub bottom_out: String,
    pub mount: String,
    pub tuning: String,
    pub plate: String,
    pub location: String,
    pub notes: String,
    pub quantity: i64,
    pub seller: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub purchase_date: String,
    pub price: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disposal_price: Option<i64>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub disposal_currency: String,
    // 키보드 처분을 취소할 때 복구할 품목 ID와 수량. 현재 장착 목록과 분리한다.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub disposal_parts: Vec<(i64, i64)>,
    pub currency: String,
    #[serde(skip)]
    pub mounted: std::collections::BTreeMap<i64, i64>,
}

impl Item {
    // 이전에 직접 만든 압력 항목도 같은 입력칸에서 편집한다. 서로 다른 기록은 보존한다.
    pub fn normalize_switch_pressures(&mut self) {
        if self.category != Category::Switch {
            return;
        }
        self.extra.retain(|(label, value)| {
            let key = label
                .split_whitespace()
                .collect::<String>()
                .to_ascii_lowercase();
            let key = key.trim_end_matches("(gf)").trim_end_matches("(g)");
            let field = match key {
                "작동압" | "입력압" | "actuationforce" => &mut self.variant,
                "바닥압" | "bottomoutforce" | "bottom-outforce" => &mut self.bottom_out,
                _ => return true,
            };
            if field.trim().is_empty() {
                field.clone_from(value);
            }
            !value.trim().is_empty() && field.trim() != value.trim()
        });
    }

    pub fn fill_specs(&mut self, data: Item) {
        for (target, source) in [
            (&mut self.name, data.name),
            (&mut self.maker, data.maker),
            (&mut self.spec, data.spec),
            (&mut self.variant, data.variant),
            (&mut self.bottom_out, data.bottom_out),
            (&mut self.subgroup, data.subgroup),
        ] {
            if target.trim().is_empty() {
                *target = source;
            }
        }
        for (key, value) in data.extra {
            if let Some((_, old)) = self.extra.iter_mut().find(|(k, _)| *k == key) {
                if old.trim().is_empty() {
                    *old = value;
                }
            } else {
                self.extra.push((key, value));
            }
        }
    }

    pub fn new(category: Category) -> Self {
        Self {
            category,
            quantity: 1,
            currency: "KRW".into(),
            ..Self::default()
        }
    }

    pub fn filter_spec(&self) -> &str {
        let value = self.spec.trim();
        let extra = |labels: &[&str]| {
            self.extra.iter().find_map(|(key, v)| {
                (labels.iter().any(|s| key.trim().eq_ignore_ascii_case(s)) && !v.trim().is_empty())
                    .then_some(v.trim())
            })
        };
        match self.category {
            Category::Keyboard if value.is_empty() => {
                extra(&["배열", "레이아웃", "layout"]).unwrap_or("")
            }
            Category::Keyboard => value,
            Category::Switch => extra(&["타입", "스위치 타입", "type", "switch type"])
                .unwrap_or_else(|| {
                    let kind = value.split('/').next().unwrap_or("").trim();
                    if kind.is_empty() {
                        self.subgroup.trim()
                    } else {
                        kind
                    }
                }),
            _ => "",
        }
    }

    pub fn spec_keywords(&self) -> String {
        let mut value = self.filter_spec().to_lowercase().replace([' ', '-'], "");
        if value.is_empty() {
            return value;
        }
        let category = match self.category {
            Category::Keyboard => {
                let number = value
                    .trim_end_matches("keys")
                    .trim_end_matches("key")
                    .trim_end_matches('키');
                if let Ok(n @ 1..=999) = number.parse::<u16>() {
                    value.push_str(&format!(" {n}키 {n}keys"));
                    match n {
                        87 | 88 => value.push_str(" tkl"),
                        104 | 105 => value.push_str(" fullsize"),
                        _ => {}
                    }
                }
                value.push_str(" 배열 layout");
                "Keyboard"
            }
            Category::Switch => {
                value.push_str(" 타입 type");
                "Switch"
            }
            _ => return String::new(),
        };
        for line in include_str!("search_terms.txt").lines() {
            let Some((cat, terms)) = line.split_once('|') else {
                continue;
            };
            if cat == category && terms.split('|').any(|term| value.contains(term)) {
                value.push(' ');
                value.push_str(terms);
            }
        }
        value
    }

    pub fn matches(&self, query: &str) -> bool {
        if query.trim().is_empty() {
            return true;
        }
        let keywords = self.spec_keywords();
        let fields = [
            keywords.as_str(),
            self.category.label(),
            &self.name,
            &self.maker,
            &self.spec,
            &self.variant,
            &self.bottom_out,
            &self.location,
            &self.notes,
            &self.seller,
            &self.purchase_date,
            &self.currency,
            &self.mount,
            &self.tuning,
            &self.plate,
            &self.keycaps,
            &self.switch_name,
            &self.color,
            if self.custom { "커스텀" } else { "" },
            if self.modes == [true; 3] {
                "트라이모드"
            } else {
                ""
            },
            if self.modes[0] { MODES[0] } else { "" },
            if self.modes[1] { MODES[1] } else { "" },
            if self.modes[2] { MODES[2] } else { "" },
        ];
        query.split_whitespace().all(|word| {
            let word = word.to_lowercase();
            fields
                .iter()
                .any(|field| field.to_lowercase().contains(&word))
                || self.subgroup.to_lowercase().contains(&word)
                || self.extra.iter().any(|(key, v)| {
                    key.to_lowercase().contains(&word) || v.to_lowercase().contains(&word)
                })
        })
    }

    pub fn remaining(&self) -> i64 {
        if matches!(self.category, Category::Switch | Category::Accessory) {
            self.quantity - self.mounted.values().sum::<i64>()
        } else {
            self.quantity
        }
    }

    pub fn disposed(&self) -> bool {
        self.disposal_price.is_some()
    }

    pub fn disposal_code(&self) -> &str {
        if self.disposal_currency.is_empty() {
            &self.currency
        } else {
            &self.disposal_currency
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("품목명을 입력해 주세요.".into());
        }
        let min = if matches!(
            self.category,
            Category::Switch | Category::Accessory | Category::Keycaps
        ) {
            0
        } else {
            1
        };
        if !(min..=999999).contains(&self.quantity) {
            return Err("보유 수량을 확인해 주세요.".into());
        }
        if self.category == Category::Keyboard && self.quantity != 1 {
            return Err("키보드는 한 대씩 등록해 주세요.".into());
        }
        if !matches!(
            self.category,
            Category::Switch | Category::Keyboard | Category::Accessory
        ) && !self.mounted.is_empty()
        {
            return Err("장착 정보를 확인해 주세요.".into());
        }
        if self.mounted.values().any(|&n| !(1..=999999).contains(&n)) || self.remaining() < 0 {
            return Err("장착 수량이 보유 수량을 초과했습니다.".into());
        }
        if !self.purchase_date.is_empty()
            && !(self.purchase_date.len() == 10
                && self.purchase_date.as_str() >= "0001-01-01"
                && self
                    .purchase_date
                    .parse::<jiff::civil::Date>()
                    .is_ok_and(|date| date.to_string() == self.purchase_date))
        {
            return Err("구매일자를 확인해 주세요.".into());
        }
        if self.price.is_some_and(|v| v < 0) {
            return Err("구매 금액은 0원 이상이어야 합니다.".into());
        }
        if self.disposal_price.is_some_and(|v| v < 0) {
            return Err("처분 금액은 0원 이상이어야 합니다.".into());
        }
        if self.disposed()
            && (self.disposal_code().len() != 3
                || !self.disposal_code().bytes().all(|c| c.is_ascii_uppercase()))
        {
            return Err("통화 코드는 USD처럼 영문 세 글자로 입력해 주세요.".into());
        }
        if self.currency.len() != 3 || !self.currency.bytes().all(|c| c.is_ascii_uppercase()) {
            return Err("통화 코드는 USD처럼 영문 세 글자로 입력해 주세요.".into());
        }
        Ok(())
    }
}

// 모든 통화에 같은 배율을 사용해 부동소수점 오차 없이 합산한다.
const SCALE: i64 = 10_000;
pub fn parse_price(input: &str) -> Result<Option<i64>, String> {
    let input = input.trim();
    if input.is_empty() {
        return Ok(None);
    }
    let (whole, fraction) = input.split_once('.').unwrap_or((input, ""));
    let invalid = "금액은 숫자로 입력해 주세요. 소수점 아래 네 자리까지 가능합니다.";
    let mut groups = whole.split(',');
    let first = groups.next().unwrap_or_default();
    if first.is_empty()
        || (whole.contains(',') && first.len() > 3)
        || groups.any(|g| g.len() != 3)
        || fraction.len() > 4
        || !fraction.bytes().all(|c| c.is_ascii_digit())
        || !whole.bytes().all(|c| c.is_ascii_digit() || c == b',')
    {
        return Err(invalid.into());
    }
    let units = whole.replace(',', "").parse::<i64>().map_err(|_| invalid)?;
    let fraction = format!("{fraction:0<4}")
        .parse::<i64>()
        .map_err(|_| invalid)?;
    units
        .checked_mul(SCALE)
        .and_then(|n| n.checked_add(fraction))
        .map(Some)
        .ok_or_else(|| invalid.into())
}

pub fn group_digits(digits: &str) -> String {
    let mut result = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            result.push(',');
        }
        result.push(c);
    }
    result
}

pub fn money(amount: i128) -> String {
    let mut result = group_digits(&(amount / i128::from(SCALE)).to_string());
    let fraction = amount % i128::from(SCALE);
    if fraction > 0 {
        result.push_str(format!(".{fraction:04}").trim_end_matches('0'));
    }
    result
}
