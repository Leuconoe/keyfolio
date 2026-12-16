use crate::i18n::tr;
use crate::{
    home::{self, MUTED, VIOLET},
    model::{Category, Item, MODES, group_digits, money, parse_price},
    options,
    store::Store,
};
use crate::{
    photo,
    switch_import::{self, Imported},
};
use eframe::egui::*;

fn price_input(ui: &mut Ui, value: &mut String) -> Response {
    let grouped = value.contains(',') && parse_price(value).is_ok();
    let response = home::input(
        ui,
        TextEdit::singleline(value)
            .desired_width(150.)
            .hint_text(tr("미입력")),
    );
    if !response.changed() {
        return response;
    }
    // 입력한 쉼표는 검증하고, 기존에 표시했던 쉼표만 숫자 편집에 맞춰 재배치한다.
    let inserted_comma = ui.input(|i| {
        i.events
            .iter()
            .any(|event| matches!(event, Event::Paste(s) | Event::Text(s) if s.contains(',')))
    });
    let text = value.trim();
    let (whole, suffix) = text.split_at(text.find('.').unwrap_or(text.len()));
    let digits = whole.replace(',', "");
    let check = if grouped && !inserted_comma {
        format!("{digits}{suffix}")
    } else {
        text.to_owned()
    };
    if !matches!(parse_price(&check), Ok(Some(_))) {
        return response;
    }
    // 소수점과 끝자리 0은 사용자가 입력한 그대로 유지한다.
    let formatted = group_digits(&digits) + suffix;
    if formatted != *value {
        if let Some(mut state) = TextEdit::load_state(ui.ctx(), response.id)
            && let Some(mut range) = state.cursor.char_range()
        {
            for cursor in [&mut range.primary, &mut range.secondary] {
                let count = value
                    .chars()
                    .take(cursor.index.0)
                    .filter(|c| c.is_ascii_digit() || *c == '.')
                    .count();
                cursor.index = formatted
                    .bytes()
                    .enumerate()
                    .filter(|(_, b)| *b != b',')
                    .take(count)
                    .last()
                    .map_or(0, |(i, _)| i + 1)
                    .into();
            }
            state.cursor.set_char_range(Some(range));
            TextEdit::store_state(ui.ctx(), response.id, state);
        }
        *value = formatted;
        ui.ctx().request_repaint();
    }
    response
}

#[test]
fn price_paste_groups_integer_and_keeps_decimal_editable() {
    let ctx = Context::default();
    let mut value = String::new();
    let mut edit = |events| {
        let input = RawInput {
            events,
            ..Default::default()
        };
        ctx.run_ui(input, |ui| {
            price_input(ui, &mut value).request_focus();
        })
        .drop_without_applying_deltas();
        value.clone()
    };
    edit(vec![]);
    assert_eq!(edit(vec![Event::Paste(" 1234567\r\n".into())]), "1,234,567");
    assert_eq!(edit(vec![Event::Text("8".into())]), "12,345,678");
    assert_eq!(edit(vec![Event::Text(".50".into())]), "12,345,678.50");
    let replace = |text: &str| {
        vec![
            Event::Key {
                key: Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::COMMAND,
            },
            Event::Paste(text.into()),
        ]
    };
    assert_eq!(edit(replace("1234.5600")), "1,234.5600");
    assert_eq!(edit(replace("1,234.5600")), "1,234.5600");
    assert_eq!(edit(replace("1,00")), "1,00");
    assert_eq!(edit(replace("1234.12345")), "1234.12345");
}

pub fn primary(text: &str) -> Button<'_> {
    Button::new(
        RichText::new(text)
            .font(home::bold(15.))
            .color(Color32::WHITE),
    )
    .fill(VIOLET)
    .corner_radius(9)
    .min_size(vec2(106., 38.))
}
pub struct Editor {
    pub item: Item,
    price: String,
    disposal_price: String,
    disposal_currency: String,
    disposal_manual: bool,
    photo: Option<Vec<u8>>,
    preview: Option<TextureHandle>,
    thumbnails: Vec<Option<TextureHandle>>,
    confirm: bool,
    error: String,
    link_filter: String,
    part_filter: String,
    history: Vec<(String, String)>,
    snapshot: crate::gallery::Snapshot,
    photo_index: usize,
    pub options: crate::gallery::Options,
    pub signature: crate::gallery::Signature,
    pending: Option<std::sync::mpsc::Receiver<Result<Imported, String>>>,
    imported: bool,
    pub auto_photo: bool,
    notice: String,
    pub read_only: bool,
    pub from_view: bool,
    pub navigate: Option<i64>,
    link_caps: bool,
    bundled: bool,
    prebuilt: crate::prebuilt::Prebuilt,
    link_switches: bool,
    currency_manual: bool,
}

pub enum Outcome {
    Cancel,
    Saved,
    Deleted,
}

fn matching_values<'a>(values: impl Iterator<Item = &'a str>, query: &str) -> Vec<&'a str> {
    let mut seen = std::collections::HashSet::new();
    let query = query.trim().to_lowercase();
    values
        .map(str::trim)
        .filter(|value| {
            let key = value.to_lowercase();
            !key.is_empty() && query.split_whitespace().all(|q| key.contains(q)) && seen.insert(key)
        })
        .collect()
}

#[test]
fn previous_entries_are_searchable_and_unique() {
    let values = [" HMX Reze ", "", "hmx reze", "HMX Violet", "한글 키캡"];
    assert_eq!(matching_values(values.into_iter(), "ReZ hmx"), ["HMX Reze"]);
    assert_eq!(matching_values(values.into_iter(), "키캡"), ["한글 키캡"]);
    assert_eq!(matching_values(values.into_iter(), "").len(), 3);
}

pub fn previous<'a>(
    ui: &mut Ui,
    value: &mut String,
    width: f32,
    hint: &str,
    values: impl Iterator<Item = &'a str>,
) {
    let mut values = values.filter(|s| !s.trim().is_empty()).peekable();
    let any = values.peek().is_some();
    let id = ui.next_auto_id();
    let reserve = if any {
        38. + ui.spacing().item_spacing.x
    } else {
        0.
    };
    home::input(
        ui,
        TextEdit::singleline(value)
            .hint_text(hint)
            .desired_width((width - reserve).max(60.))
            .margin(Margin::symmetric(9, 7)),
    );
    if any {
        ComboBox::from_id_salt(("previous", id))
            .selected_text("")
            .width(38.)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show_ui(ui, |ui| {
                let q = filter_box(ui);
                let matches = matching_values(values, &q);
                if matches.is_empty() {
                    ui.label(tr("검색 결과 없음"));
                }
                for option in matches {
                    if ui
                        .selectable_label(value.as_str() == option, option)
                        .clicked()
                    {
                        *value = option.to_owned();
                        ui.close();
                    }
                }
            })
            .response
            .on_hover_text(tr("이전 입력값 검색"));
    }
}

fn field<'a>(
    ui: &mut Ui,
    caption: &str,
    value: &mut String,
    values: impl Iterator<Item = &'a str>,
) {
    ui.vertical(|ui| {
        ui.label(RichText::new(caption).color(MUTED));
        ui.horizontal(|ui| previous(ui, value, ui.available_width(), "", values));
    });
}

fn choices<'a>(
    ui: &mut Ui,
    caption: &str,
    value: &mut String,
    choices: &[&str],
    saved: impl Iterator<Item = &'a str>,
) {
    ui.horizontal(|ui| {
        ui.add_sized([122., 32.], Label::new(caption));
        let mut localized = options::display(value, choices);
        if home::input(
            ui,
            TextEdit::singleline(&mut localized)
                .hint_text(tr("직접 입력 또는 목록에서 복수 선택"))
                .desired_width(350.),
        )
        .changed()
        {
            *value = options::from_display(&localized, choices);
        }
        ComboBox::from_id_salt(caption)
            .selected_text(tr("목록 선택"))
            .width(116.)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show_ui(ui, |ui| {
                let query = filter_box(ui);
                let mut found = false;
                let saved = saved.flat_map(|s| s.split(','));
                for choice in matching_values(choices.iter().copied().chain(saved), "") {
                    if !choice.to_lowercase().contains(&query)
                        && !tr(choice).to_lowercase().contains(&query)
                    {
                        continue;
                    }
                    found = true;
                    let selected = value.split(',').any(|part| part.trim() == choice);
                    let label = if choices.contains(&choice) {
                        tr(choice)
                    } else {
                        choice
                    };
                    if ui.selectable_label(selected, label).clicked() {
                        options::toggle(value, choice);
                    }
                }
                if !found {
                    ui.label(tr("검색 결과 없음"));
                }
            });
    });
}

fn mounted_count(item: &Item, items: &[Item], cat: Category) -> i64 {
    items
        .iter()
        .filter(|x| x.category == cat)
        .filter_map(|x| item.mounted.get(&x.id?))
        .sum()
}

pub const CURRENCIES: [&str; 8] = ["KRW", "USD", "CNY", "JPY", "EUR", "GBP", "TWD", "HKD"];
pub fn currencies(ui: &mut Ui, code: &mut String, manual: &mut bool) {
    ui.horizontal(|ui| {
        ui.label(tr("통화"));
        let mut direct = false;
        ComboBox::from_id_salt("currency")
            .width(106.)
            .height(400.)
            .truncate()
            .selected_text(if *manual {
                tr("직접 입력")
            } else {
                code.as_str()
            })
            .show_ui(ui, |ui| {
                for c in CURRENCIES {
                    if ui.selectable_label(!*manual && code == c, c).clicked() {
                        *code = c.into();
                        *manual = false;
                    }
                }
                if ui.selectable_label(*manual, tr("직접 입력")).clicked() {
                    direct = true;
                    if !*manual {
                        code.clear();
                    }
                    *manual = true;
                }
            });
        if *manual {
            let edit = home::input(
                ui,
                TextEdit::singleline(code)
                    .desired_width(61.)
                    .char_limit(3)
                    .hint_text("CAD"),
            );
            if direct {
                edit.request_focus();
            }
            code.make_ascii_uppercase();
        }
    });
}

pub fn filter_box(ui: &mut Ui) -> String {
    let id = ui.scope_id().with("filter");
    let frame = ui.ctx().cumulative_frame_nr();
    let mut filter = ui
        .data(|d| d.get_temp::<(u64, String)>(id))
        .filter(|(prior, _)| frame.saturating_sub(*prior) <= 1)
        .map(|(_, text)| text);
    let fresh = filter.is_none();
    let text = filter.get_or_insert_default();
    ui.set_min_width(205.);
    let response = home::input(
        ui,
        TextEdit::singleline(text)
            .desired_width(193.)
            .hint_text(tr("검색")),
    );
    if fresh {
        response.request_focus();
    }
    let normalized = text.trim().to_lowercase();
    ui.data_mut(|d| d.insert_temp(id, (frame, text.clone())));
    normalized
}

impl Editor {
    pub fn new(
        ctx: &Context,
        mut item: Item,
        db: &Store,
        items: &[Item],
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let mut history = Vec::new();
        if let Some(id) = item.id {
            item.gallery = crate::gallery::load(db, id)?;
            if item.category == Category::Keyboard {
                history = db.history(id)?;
            }
        }
        let photo = match item.id {
            Some(id) => db.photo(id)?,
            None => None,
        };
        let preview = photo
            .as_ref()
            .map(|img| home::texture(ctx, "preview", img))
            .transpose()?;
        let price = item.price.map(|n| money(n.into())).unwrap_or_default();
        Ok(Self {
            disposal_price: item
                .disposal_price
                .map(|n| money(n.into()))
                .unwrap_or_default(),
            disposal_currency: item.disposal_code().into(),
            disposal_manual: !CURRENCIES.contains(&item.disposal_code()),
            bundled: false,
            prebuilt: Default::default(),
            link_caps: !item.cap_links.is_empty(),
            link_switches: items.iter().any(|x| {
                x.category == Category::Switch
                    && x.id.is_some_and(|id| item.mounted.contains_key(&id))
            }),
            history,
            photo_index: 0,
            thumbnails: Vec::new(),
            snapshot: Default::default(),
            options: crate::gallery::COMPACT,
            signature: Default::default(),
            part_filter: String::new(),
            currency_manual: !CURRENCIES.contains(&item.currency.as_str()),
            auto_photo: true,
            notice: String::new(),
            read_only: false,
            from_view: false,
            navigate: None,
            item,
            price,
            photo,
            preview,
            confirm: false,
            error: String::new(),
            link_filter: String::new(),
            pending: None,
            imported: false,
        })
    }

    fn start_import(&mut self, ctx: &Context, input: String) {
        self.error.clear();
        self.notice.clear();
        self.imported = false;
        let html = switch_import::clipboard_html(&input);
        let photo = self.auto_photo && self.photo.is_none();
        let ctx = ctx.clone();
        let (sender, receiver) = std::sync::mpsc::channel();
        self.pending = Some(receiver);
        std::thread::spawn(move || {
            let _ = sender.send(switch_import::import(&input, html.as_deref(), photo));
            ctx.request_repaint();
        });
    }

    fn import_switch(&mut self, ui: &mut Ui) {
        if let Some(receiver) = &self.pending {
            match receiver.try_recv() {
                Ok(result) => {
                    self.pending = None;
                    match result {
                        Ok(data) => {
                            self.item.fill_specs(data.item);
                            self.imported = true;
                            if self.photo.is_none() && self.auto_photo {
                                if let Some(bytes) = data.photo {
                                    self.set_photo(ui.ctx(), Ok(bytes));
                                } else {
                                    self.notice =
                                        tr("사진은 이미지 복사 후 Ctrl+V로 추가해 주세요.").into();
                                }
                            }
                        }
                        Err(e) => self.error = e,
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(_) => {
                    self.pending = None;
                    self.error = "가져오기가 중단되었습니다.".into();
                }
            }
        }
        if self.pending.is_none() {
            let mut content=ui.input_mut(|i|{
                let pos=i.events.iter().position(|e|matches!(e,Event::Paste(text)
                    if text.contains("Specifications") && text.contains('\n') &&
                    (text.contains("Actuation Force")||text.contains("Profile Information")||text.contains("Bottom Out Force"))))?;
                if let Event::Paste(text)=i.events.remove(pos){Some(text)}else{None}
            });
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(MUTED, "KeyLab DB");
                if ui
                    .button(tr("복사한 사양 붙여넣기  Ctrl+V"))
                    .on_hover_text(tr(
                        "스위치를 고른 뒤 상세 페이지 본문을 Ctrl+A → Ctrl+C로 복사하세요.",
                    ))
                    .clicked()
                {
                    content = arboard::Clipboard::new()
                        .and_then(|mut cb| cb.get_text())
                        .ok();
                    if content.is_none() {
                        self.error = "먼저 제품 페이지 전체를 복사해 주세요.".into();
                    }
                }
                ui.checkbox(&mut self.auto_photo, tr("제품 사진 포함"))
                    .on_hover_text(tr("지원하는 판매자 사이트에서 대표 사진을 내려받습니다."));
            });
            if let Some(input) = content {
                self.start_import(ui.ctx(), input);
            }
        }
        if self.pending.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tr("제품 정보를 확인하고 있습니다."));
            });
        }
        if self.imported {
            ui.colored_label(
                VIOLET,
                format!("{} {}", tr("사양을 입력했습니다."), self.notice),
            );
        }
    }

    fn set_photo(&mut self, ctx: &Context, result: Result<Vec<u8>, String>) {
        match result.and_then(|bytes| {
            Ok((
                home::texture(ctx, "preview", &bytes).map_err(|e| e.to_string())?,
                bytes,
            ))
        }) {
            Ok((texture, bytes)) => {
                if self.photo.is_some() {
                    self.item.gallery.push(bytes);
                    self.photo_index = self.item.gallery.len();
                } else {
                    self.photo = Some(bytes);
                    self.photo_index = 0;
                }
                self.preview = Some(texture);
                self.notice.clear();
                self.error.clear();
            }
            Err(e) => self.error = e,
        }
    }

    fn current_photo(&self) -> Option<&[u8]> {
        if self.photo_index == 0 {
            self.photo.as_deref()
        } else {
            self.item
                .gallery
                .get(self.photo_index - 1)
                .map(Vec::as_slice)
        }
    }
    fn photo_nav(&mut self, ui: &mut Ui) {
        if self.item.gallery.is_empty() {
            return;
        }
        ui.horizontal(|ui| {
            let count = self.item.gallery.len() + 1;
            let prev = self.photo_index;
            if ui.button(tr("이전 사진")).clicked() {
                self.photo_index = (prev + count - 1) % count;
            }
            ui.label(format!("{} / {}", self.photo_index + 1, count));
            if ui.button(tr("다음 사진")).clicked() {
                self.photo_index = (prev + 1) % count;
            }
            if prev != self.photo_index {
                self.preview = self
                    .current_photo()
                    .and_then(|p| home::texture(ui.ctx(), "photo", p).ok());
            }
            if self.photo_index == 0 {
                ui.colored_label(VIOLET, tr("대표 사진"));
            }
        });
    }

    fn picture(&mut self, ui: &mut Ui) {
        if let Some(img) = ui.input(|i| {
            i.events.iter().find_map(|e| {
                if let Event::PasteImage(img) = e {
                    Some(img.clone())
                } else {
                    None
                }
            })
        }) {
            self.set_photo(ui.ctx(), photo::pasted(&img));
        }
        // 원본은 저장용으로 유지하고 작은 미리보기만 한 번씩 만든다.
        for bytes in self
            .photo
            .iter()
            .chain(self.item.gallery.iter())
            .skip(self.thumbnails.len())
        {
            let thumb = image::load_from_memory(bytes).ok().map(|img| {
                let img = img.thumbnail(240, 180).into_rgba8();
                let buf = ColorImage::from_rgba_unmultiplied(
                    [img.width() as usize, img.height() as usize],
                    img.as_raw(),
                );
                ui.ctx()
                    .load_texture("editor-thumbnail", buf, TextureOptions::LINEAR)
            });
            self.thumbnails.push(thumb);
        }
        ui.horizontal(|ui| {
            let tile = vec2(80., 64.);
            if ui
                .add_sized(
                    tile,
                    Button::new(RichText::new("+").size(28.).color(VIOLET))
                        .fill(Color32::from_rgb(246, 244, 255))
                        .corner_radius(9)
                        .stroke(Stroke::new(1., home::LINE)),
                )
                .on_hover_text(tr("+ 사진 추가"))
                .clicked()
                && let Some(paths) = rfd::FileDialog::new()
                    .add_filter(tr("이미지"), &["png", "jpg", "jpeg", "webp"])
                    .pick_files()
            {
                for path in paths {
                    self.set_photo(
                        ui.ctx(),
                        image::open(path)
                            .map_err(|e| e.to_string())
                            .and_then(photo::encode),
                    );
                }
            }
            ScrollArea::horizontal()
                .id_salt("editor-photos")
                .max_width((ui.available_width() - 232.).max(90.))
                .show(ui, |ui| {
                    ui.set_min_height(tile.y);
                    for (index, texture) in self.thumbnails.iter().enumerate() {
                        let (rect, response) = ui.allocate_exact_size(tile, Sense::click());
                        if let Some(tex) = texture {
                            let uv = crate::views::cover_uv(tex.resolution_vec2(), tile);
                            ui.painter().add(
                                epaint::RectShape::filled(rect, 8, Color32::WHITE)
                                    .with_texture(tex.id(), uv),
                            );
                        }
                        if index == self.photo_index || response.hovered() {
                            ui.painter().rect_stroke(
                                rect,
                                8,
                                Stroke::new(2., VIOLET),
                                StrokeKind::Inside,
                            );
                        }
                        if response.clicked() {
                            self.photo_index = index;
                        }
                        if let Some(tex) = texture {
                            response.on_hover_ui(|ui| {
                                ui.image((tex.id(), tex.resolution_vec2()));
                            });
                        }
                    }
                });
            ui.vertical(|ui| {
                ui.set_width(222.);
                ui.spacing_mut().item_spacing.y = 4.;
                ui.spacing_mut().interact_size.y = 30.;
                if ui.button(tr("사진 붙여넣기  Ctrl+V")).clicked() {
                    self.set_photo(ui.ctx(), photo::clipboard());
                }
                if self.photo.is_none() {
                    ui.weak(tr("여러 장을 선택할 수 있습니다."));
                    return;
                }
                ui.horizontal(|ui| {
                    if let Some(main) = &mut self.photo {
                        if self.photo_index == 0 {
                            ui.colored_label(VIOLET, tr("대표 사진"));
                        } else if ui.button(tr("대표로 지정")).clicked() {
                            std::mem::swap(main, &mut self.item.gallery[self.photo_index - 1]);
                            self.thumbnails.swap(0, self.photo_index);
                            self.photo_index = 0;
                        }
                    }
                    if self.photo.is_some() && ui.button(tr("사진 제거")).clicked() {
                        if self.photo_index < self.thumbnails.len() {
                            self.thumbnails.remove(self.photo_index);
                        }
                        if self.photo_index > 0 {
                            self.item.gallery.remove(self.photo_index - 1);
                        } else {
                            self.photo = if self.item.gallery.is_empty() {
                                None
                            } else {
                                Some(self.item.gallery.remove(0))
                            };
                        }
                        self.photo_index = 0;
                        self.preview = self
                            .photo
                            .as_ref()
                            .and_then(|p| home::texture(ui.ctx(), "photo", p).ok());
                    }
                });
            });
        });
    }

    fn links(&mut self, ui: &mut Ui, items: &[Item], accessories: bool) {
        let it = &mut self.item;
        let board = it.category == Category::Keyboard;
        let filter = if accessories {
            &mut self.part_filter
        } else {
            &mut self.link_filter
        };
        let target = if accessories {
            Category::Accessory
        } else if board {
            Category::Switch
        } else {
            Category::Keyboard
        };
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(if accessories {
                    tr("장착한 액세서리·비품")
                } else if board {
                    tr("장착한 스위치")
                } else {
                    tr("장착한 키보드")
                })
                .font(home::bold(16.)),
            );
            if !board {
                ui.colored_label(
                    VIOLET,
                    tr("남은 수량 {n}개").replace("{n}", &it.remaining().to_string()),
                );
            }
        });
        let mut others: Vec<_> = items
            .iter()
            .filter(|x| x.category == target && !x.disposed() && x.quantity > 0)
            .collect();
        if others.is_empty() {
            ui.label(
                tr("{category} 등록 후 장착 수량을 입력할 수 있습니다.")
                    .replace("{category}", tr(target.label())),
            );
            return;
        }
        {
            home::input(
                ui,
                TextEdit::singleline(filter).hint_text(tr("장착 대상 검색")),
            );
        }
        others.sort_by_key(|x| !it.mounted.contains_key(&x.id.unwrap()));
        let mut found = false;
        for other in others.into_iter().filter(|x| x.matches(filter)) {
            found = true;
            let id = other.id.unwrap();
            ui.push_id(id, |ui| {
                ui.horizontal(|ui| {
                    let mut n = it.mounted.get(&id).copied().unwrap_or(0);
                    let max = if board {
                        other.remaining()
                            + it.id
                                .and_then(|b| other.mounted.get(&b))
                                .copied()
                                .unwrap_or_default()
                    } else {
                        it.quantity
                    };
                    let limit = max.max(n);
                    if home::input(ui, DragValue::new(&mut n).range(0..=limit).suffix(tr("개")))
                        .changed()
                    {
                        if n == 0 {
                            it.mounted.remove(&id);
                        } else {
                            it.mounted.insert(id, n);
                        }
                    }
                    ui.add(
                        Label::new(format!("{}  {}  ·  #{}", other.name, other.maker, id))
                            .truncate(),
                    );
                    if board {
                        ui.colored_label(
                            MUTED,
                            tr("최대 {max}개").replace("{max}", &max.to_string()),
                        );
                    }
                })
            });
        }
        if !found {
            ui.label(tr("검색 결과 없음"));
        }
    }

    fn tabs(&mut self, ui: &mut Ui) {
        if self.item.id.is_none() {
            ui.horizontal_wrapped(|ui| {
                for cat in Category::ALL {
                    if ui
                        .selectable_label(self.item.category == cat, tr(cat.label()))
                        .clicked()
                        && cat != self.item.category
                    {
                        let i = &mut self.item;
                        self.pending = None;
                        self.imported = false;
                        self.bundled = false;
                        self.link_caps = false;
                        self.link_switches = false;
                        i.cap_links.clear();
                        i.color.clear();
                        i.switch_name.clear();
                        i.manual_count = 0;
                        i.pending_switch_id = None;
                        self.error.clear();
                        i.category = cat;
                        i.subgroup.clear();
                        i.spec.clear();
                        i.variant.clear();
                        i.mounted.clear();
                        i.bottom_out.clear();
                        i.mount.clear();
                        i.tuning.clear();
                        i.plate.clear();
                        i.keycaps.clear();
                        i.custom = false;
                        i.modes = [false; 3];
                        i.quantity = 1;
                        self.link_filter.clear();
                    }
                }
            });
        }
    }

    fn form(&mut self, ui: &mut Ui, items: &[Item], groups: &[(Category, String)]) {
        self.picture(ui);
        if self.item.category == Category::Switch {
            self.import_switch(ui);
        }
        ui.separator();
        let i = &mut self.item;
        let cat = i.category;
        let saved = items.iter().filter(|it| it.category == cat);
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("하위 카테고리"));
            home::input(
                ui,
                TextEdit::singleline(&mut i.subgroup)
                    .desired_width(285.)
                    .hint_text(tr("새 이름 입력 후 저장하면 추가됩니다")),
            );
            ComboBox::from_id_salt("subgroup")
                .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
                .selected_text(tr("등록된 분류"))
                .width(135.)
                .show_ui(ui, |ui| {
                    let q = filter_box(ui);
                    if ui
                        .selectable_value(&mut i.subgroup, String::new(), tr("미분류"))
                        .clicked()
                    {
                        ui.close();
                    }
                    for (_, group) in groups
                        .iter()
                        .filter(|(c, g)| *c == cat && g.to_lowercase().contains(&q))
                    {
                        if ui
                            .selectable_value(&mut i.subgroup, group.clone(), group)
                            .clicked()
                        {
                            ui.close();
                        }
                    }
                });
        });
        ui.columns(2, |cols| {
            field(
                &mut cols[0],
                tr("품목명 *"),
                &mut i.name,
                saved.clone().map(|it| it.name.as_str()),
            );
            field(
                &mut cols[1],
                if cat == Category::Artisan {
                    tr("작가 / 메이커")
                } else {
                    tr("제조사")
                },
                &mut i.maker,
                saved.clone().map(|it| it.maker.as_str()),
            );
        });
        if cat == Category::Switch {
            ui.columns(2, |cols| {
                field(
                    &mut cols[0],
                    tr(cat.fields().1),
                    &mut i.variant,
                    saved.clone().map(|it| it.variant.as_str()),
                );
                field(
                    &mut cols[1],
                    tr("바닥압 (gf)"),
                    &mut i.bottom_out,
                    saved.clone().map(|it| it.bottom_out.as_str()),
                );
            });
        }
        ui.collapsing(tr("상세 사양 및 튜닝"), |ui| {
            ui.columns(2, |cols| {
                let (a, b) = cat.fields();
                field(
                    &mut cols[0],
                    tr(a),
                    &mut i.spec,
                    saved.clone().map(|it| it.spec.as_str()),
                );
                if cat == Category::Switch {
                    cols[1].checkbox(&mut i.custom, tr("커스텀 스위치"));
                } else {
                    field(
                        &mut cols[1],
                        tr(b),
                        &mut i.variant,
                        saved.clone().map(|it| it.variant.as_str()),
                    );
                }
            });
            if cat == Category::Keyboard {
                ui.columns(2, |cols| {
                    field(
                        &mut cols[0],
                        tr("색상"),
                        &mut i.color,
                        saved.clone().map(|it| it.color.as_str()),
                    );
                    cols[1].checkbox(&mut i.custom, tr("커스텀 키보드"));
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(tr("연결 모드"));
                    let mut tri = i.modes == [true; 3];
                    if ui.checkbox(&mut tri, tr("트라이모드")).changed() {
                        i.modes = [tri; 3];
                    }
                    ui.separator();
                    for (value, mode) in i.modes.iter_mut().zip(MODES) {
                        ui.checkbox(value, tr(mode));
                    }
                });
                choices(
                    ui,
                    tr("결합 방식"),
                    &mut i.mount,
                    options::MOUNTS,
                    saved.clone().map(|it| it.mount.as_str()),
                );
                choices(
                    ui,
                    tr("폼 및 하우징 튜닝"),
                    &mut i.tuning,
                    options::TUNING,
                    saved.clone().map(|it| it.tuning.as_str()),
                );
                choices(
                    ui,
                    tr("보강판"),
                    &mut i.plate,
                    options::PLATES,
                    saved.clone().map(|it| it.plate.as_str()),
                );
            }
        });
        if i.disposed() {
            ui.label(tr("처분을 취소한 뒤 장착할 수 있습니다."));
        } else if cat == Category::Keyboard {
            ui.separator();
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.link_caps, tr("키캡 연결"));
                if self.link_caps {
                    let current = items
                        .iter()
                        .find(|x| x.id.is_some_and(|id| i.cap_links.contains(&id)));
                    let title = current.map_or(tr("키캡 세트 선택"), |k| k.name.as_str());
                    ComboBox::from_id_salt("caps")
                        .width(336.)
                        .truncate()
                        .selected_text(title)
                        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
                        .show_ui(ui, |ui| {
                            let q = filter_box(ui);
                            let mut found = false;
                            for caps in items.iter().filter(|k| {
                                k.category == Category::Keycaps
                                    && !k.disposed()
                                    && k.quantity > 0
                                    && k.matches(&q)
                            }) {
                                found = true;
                                let id = caps.id.unwrap();
                                if ui
                                    .selectable_label(
                                        i.cap_links.contains(&id),
                                        format!("{}  {}  #{}", caps.name, caps.maker, id),
                                    )
                                    .clicked()
                                {
                                    i.cap_links.clear();
                                    i.cap_links.insert(id);
                                    ui.close();
                                }
                            }
                            if !found {
                                ui.label(tr("선택 가능한 키캡이 없습니다."));
                            }
                        });
                } else {
                    previous(
                        ui,
                        &mut i.keycaps,
                        332.,
                        tr("장착 키캡 이름 직접 입력"),
                        saved.clone().map(|it| it.keycaps.as_str()).chain(
                            items
                                .iter()
                                .filter(|it| it.category == Category::Keycaps)
                                .map(|it| it.name.as_str()),
                        ),
                    );
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut self.link_switches, tr("스위치 연결"));
                if self.link_switches {
                    ui.label(tr("총 {n}개 장착").replace(
                        "{n}",
                        &mounted_count(i, items, Category::Switch).to_string(),
                    ));
                } else {
                    previous(
                        ui,
                        &mut i.switch_name,
                        332.,
                        tr("스위치 이름 직접 입력"),
                        saved.clone().map(|it| it.switch_name.as_str()).chain(
                            items
                                .iter()
                                .filter(|it| it.category == Category::Switch)
                                .map(|it| it.name.as_str()),
                        ),
                    );
                }
            });
            if self.link_switches {
                if self.item.id.is_none() {
                    ui.horizontal_wrapped(|ui| {
                        ui.selectable_value(&mut self.bundled, false, tr("기존 재고 연결"));
                        ui.selectable_value(
                            &mut self.bundled,
                            true,
                            tr("완제 포함 스위치 신규 등록"),
                        );
                    });
                }
                if self.bundled {
                    self.prebuilt.show(ui, items);
                } else {
                    self.links(ui, items, false);
                }
            } else if !self.item.switch_name.trim().is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(tr("장착 수량 *"));
                    home::input(
                        ui,
                        DragValue::new(&mut self.item.manual_count)
                            .range(0..=999999)
                            .suffix(tr("개")),
                    );
                    ui.weak(tr(
                        "입력한 수량만큼 스위치 탭의 보유·장착 수량이 늘어납니다.",
                    ));
                });
            }
            let parts = mounted_count(&self.item, items, Category::Accessory);
            CollapsingHeader::new(
                tr("액세서리·비품 연결  ·  {parts}개 장착 중")
                    .replace("{parts}", &parts.to_string()),
            )
            .id_salt("parts_mount")
            .show(ui, |ui| self.links(ui, items, true));
        } else if matches!(cat, Category::Switch | Category::Accessory) {
            let count = i.mounted.values().sum::<i64>();
            CollapsingHeader::new(
                tr("키보드별 장착 수량  ·  {count}개 장착 중")
                    .replace("{count}", &count.to_string()),
            )
            .id_salt("switch_mount")
            .show(ui, |ui| self.links(ui, items, false));
        }
        ui.separator();
        let i = &mut self.item;
        ui.columns(2, |cols| {
            field(
                &mut cols[0],
                if cat == Category::Artisan {
                    tr("보관함 / 장착 위치")
                } else {
                    tr("보관 위치")
                },
                &mut i.location,
                saved.clone().map(|it| it.location.as_str()),
            );
            field(
                &mut cols[1],
                tr("구매처 / 입수 경로"),
                &mut i.seller,
                saved.clone().map(|it| it.seller.as_str()),
            );
        });
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if cat != Category::Keyboard {
                ui.label(tr("보유 수량"));
                let min = if matches!(
                    cat,
                    Category::Switch | Category::Accessory | Category::Keycaps
                ) {
                    0
                } else {
                    1
                };
                home::input(ui, DragValue::new(&mut i.quantity).range(min..=999999));
                ui.separator();
            }
            ui.horizontal(|ui| {
                ui.label(tr("총 구매가"));
                price_input(ui, &mut self.price);
                currencies(ui, &mut i.currency, &mut self.currency_manual);
            });
        });
        ui.horizontal(|ui| {
            ui.label(tr("처분 금액"));
            price_input(ui, &mut self.disposal_price);
            if self.disposal_price.trim().is_empty() {
                ui.colored_label(MUTED, tr("금액을 입력하면 처분중으로 표시됩니다."));
            } else {
                ui.push_id("disposal-currency", |ui| {
                    currencies(ui, &mut self.disposal_currency, &mut self.disposal_manual)
                });
            }
        });
        ui.horizontal(|ui| {
            let mut enabled = !i.purchase_date.is_empty();
            ui.checkbox(&mut enabled, tr("구매일자"));
            if enabled {
                let mut date = i
                    .purchase_date
                    .parse::<jiff::civil::Date>()
                    .unwrap_or_else(|_| jiff::ZonedDateTime::now().date());
                ui.add(
                    egui_extras::DatePickerButton::new(&mut date)
                        .id_salt("purchase_date")
                        .calendar_week(false)
                        .show_icon(false),
                );
                i.purchase_date = date.to_string();
            } else {
                i.purchase_date.clear();
                ui.colored_label(MUTED, tr("미입력"));
            }
        });
        field(
            ui,
            tr("메모"),
            &mut self.item.notes,
            saved.clone().map(|it| it.notes.as_str()),
        );
        ui.separator();
        ui.label(RichText::new(tr("사용자 항목")).font(home::bold(16.)));
        let mut remove = None;
        for (index, (label, value)) in self.item.extra.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                let extras = saved.clone().flat_map(|it| it.extra.iter());
                previous(
                    ui,
                    label,
                    192.,
                    tr("항목명"),
                    extras.clone().map(|(key, _)| key.as_str()),
                );
                let key = label.trim().to_lowercase();
                previous(
                    ui,
                    value,
                    328.,
                    tr("값"),
                    extras
                        .filter(|(k, _)| !key.is_empty() && k.trim().to_lowercase() == key)
                        .map(|(_, v)| v.as_str()),
                );
                if ui.button(tr("제거")).clicked() {
                    remove = Some(index);
                }
            });
        }
        if let Some(index) = remove {
            self.item.extra.remove(index);
        }
        if ui.button(tr("+ 사용자 항목 추가")).clicked() {
            self.item.extra.push(Default::default());
        }
    }

    fn draft(&self, items: &[Item]) -> Result<Item, String> {
        let mut draft = self.item.clone();
        draft.disposal_price = parse_price(&self.disposal_price)?;
        draft.disposal_currency = if draft.disposed() {
            self.disposal_currency.to_ascii_uppercase()
        } else {
            String::new()
        };
        draft.normalize_switch_pressures();
        if draft.category == Category::Keyboard {
            if self.link_switches || draft.switch_name.trim().is_empty() {
                draft.switch_name.clear();
                draft.pending_switch_id = None;
                draft.manual_count = 0;
            } else if draft.manual_count == 0 && !self.item.disposed() {
                let unchanged = draft.pending_switch_id.is_some_and(|id| {
                    items
                        .iter()
                        .any(|i| i.id == Some(id) && i.name == draft.switch_name)
                });
                if !unchanged {
                    return Err("기본 스위치 이름과 장착 수량을 입력해 주세요.".into());
                }
            }
            if !self.link_caps {
                draft.cap_links.clear();
            } else if draft.cap_links.is_empty() {
                return Err("연결할 키캡 세트를 선택해 주세요.".into());
            }
            if !self.link_switches || self.bundled {
                draft.mounted.retain(|id, _| {
                    items
                        .iter()
                        .any(|x| x.id == Some(*id) && x.category == Category::Accessory)
                });
            } else if mounted_count(&draft, items, Category::Switch) == 0 {
                return Err("연결할 스위치 수량을 입력하거나 스위치 연결을 해제해 주세요.".into());
            }
        }
        draft.validate()?;
        Ok(draft)
    }

    fn confirm_disposal(&self, draft: &Item, items: &[Item]) -> Result<bool, String> {
        if self.item.disposed() == draft.disposed() {
            return Ok(true);
        }
        if draft.category != Category::Keyboard
            && (!draft.mounted.is_empty() || !draft.cap_links.is_empty())
        {
            return Err("장착 중인 부품은 먼저 키보드에서 분리해 주세요.".into());
        }
        let mut lines = vec![draft.name.clone()];
        let changes = if let Some(amount) = draft.disposal_price {
            if draft.manual_count > 0 {
                lines.push(format!(
                    "{} × {} → 0",
                    draft.switch_name, draft.manual_count
                ));
            }
            lines.push(format!(
                "{} · {} {}",
                tr("처분중"),
                draft.disposal_code(),
                money(amount.into())
            ));
            if self.bundled && self.link_switches {
                lines.push(format!(
                    "{}  {} → 0",
                    self.prebuilt.name, self.prebuilt.count
                ));
            }
            draft
                .mounted
                .iter()
                .map(|(&id, &n)| (id, -n))
                .chain(draft.cap_links.iter().map(|&id| (id, -1)))
                .collect::<Vec<_>>()
        } else {
            lines.push(tr("보유중").into());
            self.item.disposal_parts.clone()
        };
        if !changes.is_empty() || (self.bundled && self.link_switches) {
            lines.push(
                tr(if draft.disposed() {
                    "장착 연결을 해제하고 아래 수량으로 재고를 변경합니다."
                } else {
                    "처분 전 재고와 장착 연결을 복구합니다."
                })
                .into(),
            );
        }
        for (id, n) in changes {
            let part = items
                .iter()
                .find(|x| x.id == Some(id))
                .ok_or("장착 대상을 확인해 주세요.")?;
            let after = part
                .quantity
                .checked_add(n)
                .filter(|n| (0..=999999).contains(n))
                .ok_or("보유 수량을 확인해 주세요.")?;
            lines.push(format!(
                "{} (#{id})  {} → {after}",
                part.name, part.quantity
            ));
        }
        Ok(rfd::MessageDialog::new()
            .set_title(tr("처분 상태 변경"))
            .set_description(lines.join("\n"))
            .set_level(rfd::MessageLevel::Warning)
            .set_buttons(rfd::MessageButtons::OkCancel)
            .show()
            == rfd::MessageDialogResult::Ok)
    }

    fn view(&mut self, ctx: &Context, items: &[Item]) -> Option<Outcome> {
        let mut out = None;
        if self.snapshot.active {
            let photo = if self.photo_index == 0 {
                self.photo.as_deref()
            } else {
                self.item
                    .gallery
                    .get(self.photo_index - 1)
                    .map(Vec::as_slice)
            };
            self.snapshot.show(
                ctx,
                &self.item,
                items,
                &mut self.options,
                &mut self.signature,
                photo,
            );
            return None;
        }
        let modal = Modal::new(Id::unique("details"))
            .frame(
                Frame::new()
                    .inner_margin(25)
                    .corner_radius(18)
                    .fill(Color32::WHITE),
            )
            .show(ctx, |ui| {
                ui.set_width(620.);
                self.photo_nav(ui);
                let item = &self.item;
                ui.colored_label(
                    VIOLET,
                    format!(
                        "{}  ·  {}  ·  #{}",
                        tr("보기 모드"),
                        tr(item.category.label()),
                        item.id.unwrap_or_default()
                    ),
                );
                ui.heading(&item.name);
                ui.separator();
                ScrollArea::vertical()
                    .id_salt(("details", item.id))
                    .max_height(ctx.content_rect().height() - 230.)
                    .show(ui, |ui| {
                        if let Some(photo) = &self.preview {
                            let size = photo.resolution_vec2();
                            ui.vertical_centered(|ui| {
                                ui.image((photo.id(), size * (565. / size.x).min(240. / size.y)));
                            });
                        }
                        let mut rows = Vec::<(&str, String)>::new();
                        rows.push((tr("제조사 / 작가"), item.maker.clone()));
                        rows.push((tr("하위 카테고리"), item.subgroup.clone()));
                        if item.custom {
                            rows.push((tr("구분"), tr("커스텀").into()));
                        }
                        let (a, b) = item.category.fields();
                        rows.push((tr(a), item.spec.clone()));
                        rows.push((tr(b), item.variant.clone()));
                        if item.category == Category::Keyboard {
                            rows.push((tr("색상"), item.color.clone()));
                            let mut modes = MODES
                                .into_iter()
                                .zip(item.modes)
                                .filter_map(|(m, on)| on.then_some(tr(m)))
                                .collect::<Vec<_>>()
                                .join(" · ");
                            if item.modes == [true; 3] {
                                modes = format!("{} ({modes})", tr("트라이모드"));
                            }
                            rows.extend([
                                (tr("연결 모드"), modes),
                                (
                                    tr("결합 방식"),
                                    options::display(&item.mount, options::MOUNTS),
                                ),
                                (
                                    tr("폼 및 하우징 튜닝"),
                                    options::display(&item.tuning, options::TUNING),
                                ),
                                (tr("보강판"), options::display(&item.plate, options::PLATES)),
                            ]);
                            if item.cap_links.is_empty() {
                                rows.push((tr("장착 키캡"), item.keycaps.clone()));
                            }
                            if mounted_count(item, items, Category::Switch) == 0 {
                                rows.push((tr("스위치"), item.switch_name.clone()));
                            }
                        } else if matches!(item.category, Category::Switch | Category::Accessory) {
                            rows.push((tr("바닥압 (gf)"), item.bottom_out.clone()));
                            rows.push((
                                tr("재고"),
                                crate::i18n::stock(item.quantity, item.remaining()),
                            ));
                        } else {
                            rows.push((tr("보유 수량"), item.quantity.to_string()));
                        }
                        rows.extend([
                            (tr("보관 위치"), item.location.clone()),
                            (tr("구매처"), item.seller.clone()),
                            (tr("구매일자"), item.purchase_date.clone()),
                        ]);
                        if let Some(price) = item.price {
                            rows.push((
                                tr("총 구매가"),
                                format!("{} {}", item.currency, money(price.into())),
                            ));
                        }
                        if let Some(amount) = item.disposal_price {
                            rows.push((
                                tr("처분 금액"),
                                format!(
                                    "{} {} · {}",
                                    item.disposal_code(),
                                    money(amount.into()),
                                    tr("처분중")
                                ),
                            ));
                        }
                        rows.extend(item.extra.iter().map(|(k, v)| (k.as_str(), v.clone())));
                        rows.push((tr("메모"), item.notes.clone()));
                        for (label, val) in rows {
                            if val.trim().is_empty() {
                                continue;
                            }
                            ui.horizontal_top(|ui| {
                                ui.allocate_ui(vec2(146., 19.), |ui| {
                                    ui.colored_label(MUTED, label);
                                });
                                ui.add(Label::new(val).wrap().selectable(true));
                            });
                        }
                        if !self.history.is_empty() {
                            ui.collapsing(tr("빌드 변경 이력"), |ui| {
                                for (time, summary) in &self.history {
                                    ui.colored_label(VIOLET, time);
                                    ui.add(Label::new(summary).wrap());
                                }
                            });
                        }
                        if !item.pending_boards.is_empty() || item.pending_switch_id.is_some() {
                            ui.separator();
                            ui.strong(tr("장착 수량 미입력"));
                            for target in items.iter().filter(|t| {
                                t.id.is_some_and(|id| {
                                    item.pending_boards.contains(&id)
                                        || item.pending_switch_id == Some(id)
                                })
                            }) {
                                if ui
                                    .link(format!(
                                        "{} · {}",
                                        tr(target.category.label()),
                                        target.name
                                    ))
                                    .clicked()
                                {
                                    self.navigate = target.id;
                                }
                            }
                        }
                        if !item.cap_links.is_empty() || !item.mounted.is_empty() {
                            ui.separator();
                            ui.label(RichText::new(tr("연결된 소장품")).font(home::bold(16.)));
                            for target in items {
                                let Some(id) = target.id else { continue };
                                if item.cap_links.contains(&id) || item.mounted.contains_key(&id) {
                                    let n = item.mounted.get(&id).map_or(String::new(), |qty| {
                                        format!(" · {qty}{}", tr("개"))
                                    });
                                    if ui
                                        .link(format!(
                                            "{}  ·  {} (#{id}){n}",
                                            tr(target.category.label()),
                                            target.name
                                        ))
                                        .clicked()
                                    {
                                        self.navigate = Some(id);
                                    }
                                }
                            }
                        }
                    });
                ui.separator();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(primary(tr("수정"))).clicked() {
                        self.read_only = false;
                        self.from_view = true;
                    }
                    if item.category == Category::Keyboard
                        && ui.button(tr("공유용 스냅샷")).clicked()
                    {
                        self.snapshot.active = true;
                    }
                    if ui.button(tr("닫기")).clicked() {
                        out = Some(Outcome::Cancel);
                    }
                });
            });
        if modal.should_close() {
            out = Some(Outcome::Cancel);
        }
        out
    }

    pub fn show(
        &mut self,
        ctx: &Context,
        items: &[Item],
        groups: &[(Category, String)],
        store: &mut Store,
    ) -> Option<Outcome> {
        if self.read_only {
            return self.view(ctx, items);
        }
        let mut result = None;
        let modal = Modal::new(Id::unique("editor"))
            .frame(
                Frame::new()
                    .inner_margin(24)
                    .corner_radius(18)
                    .fill(Color32::WHITE),
            )
            .show(ctx, |ui| {
                ui.set_width(650.);
                ui.set_height((ctx.content_rect().height() - 74.).clamp(296., 764.));
                let title = if self.item.id.is_some() {
                    tr("{category} 정보 수정").replace("{category}", tr(self.item.category.label()))
                } else {
                    tr("소장품 등록").into()
                };
                ui.horizontal(|ui| {
                    ui.heading(title);
                    if self.item.id.is_some() {
                        ui.colored_label(VIOLET, tr("수정 모드"));
                    }
                });
                self.tabs(ui);
                let footer_height = if self.error.is_empty() { 62. } else { 94. };
                let scroll_height = (ui.available_height() - footer_height).max(100.);
                ScrollArea::vertical()
                    .id_salt(("form", self.item.category as u8))
                    .max_height(scroll_height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(636.);
                        self.form(ui, items, groups);
                    });
                ui.separator();
                if !self.error.is_empty() {
                    ui.add_sized(
                        [ui.available_width(), 23.],
                        Label::new(RichText::new(tr(&self.error)).color(Color32::DARK_RED))
                            .truncate(),
                    )
                    .on_hover_text(tr(&self.error));
                }
                ui.horizontal(|ui| {
                    if let Some(id) = self.item.id {
                        if self.confirm {
                            if ui
                                .button(RichText::new(tr("삭제 확정")).color(Color32::DARK_RED))
                                .clicked()
                            {
                                match store.delete(id) {
                                    Ok(()) => result = Some(Outcome::Deleted),
                                    Err(e) => self.error = e.to_string(),
                                }
                            }
                            if ui.button(tr("유지")).clicked() {
                                self.confirm = false;
                            }
                        } else if ui.button(tr("삭제")).clicked() {
                            self.confirm = true;
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add_enabled(self.pending.is_none(), primary(tr("저장")))
                            .clicked()
                        {
                            self.item.name = self.item.name.trim().into();
                            self.item.subgroup = self.item.subgroup.trim().into();
                            self.item.currency.make_ascii_uppercase();
                            let saved = parse_price(&self.price).and_then(|price| {
                                self.item.price = price;
                                let draft = self.draft(items)?;
                                if !self.confirm_disposal(&draft, items)? {
                                    return Ok(None);
                                }
                                if self.bundled
                                    && self.link_switches
                                    && draft.category == Category::Keyboard
                                {
                                    store.save_prebuilt(
                                        &draft,
                                        self.photo.as_deref(),
                                        &self.prebuilt,
                                    )
                                } else {
                                    store.save(&draft, self.photo.as_deref())
                                }
                                .map(Some)
                                .map_err(|e| e.to_string())
                            });
                            match saved {
                                Ok(Some(_)) => result = Some(Outcome::Saved),
                                Ok(None) => self.error.clear(),
                                Err(e) => self.error = e,
                            }
                        }
                        if ui.button(tr("취소")).clicked() {
                            result = Some(Outcome::Cancel);
                        }
                        if self.item.category == Category::Switch {
                            ui.add_space(10.);
                            let url = "https://www.keylabdb.com/en/switches";
                            if ui
                                .add(
                                    Button::new(RichText::new(tr("KeyLab DB 열기 ↗")).color(MUTED))
                                        .frame(false),
                                )
                                .on_hover_text(url)
                                .clicked()
                            {
                                ui.ctx().open_url(OpenUrl::new_tab(url));
                            }
                        }
                    });
                });
            });
        if !modal.any_popup_open && ctx.input(|i| i.key_pressed(Key::Escape)) {
            return Some(Outcome::Cancel);
        }
        result
    }
}
