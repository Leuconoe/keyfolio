use crate::{
    home::{self, MUTED, VIOLET},
    model::{Category, Item, MODES, money, parse_price},
    options,
    store::Store,
};
use eframe::egui::*;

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
    photo: Option<Vec<u8>>,
    preview: Option<TextureHandle>,
    confirm: bool,
    error: String,
    link_filter: String,
    source: String,
    pending: Option<std::sync::mpsc::Receiver<Result<Item, String>>>,
    imported: bool,
}

pub enum Outcome {
    Cancel,
    Saved,
    Deleted,
}

fn field(ui: &mut Ui, caption: &str, value: &mut String) {
    ui.vertical(|ui| {
        ui.label(RichText::new(caption).color(MUTED));
        ui.add(
            TextEdit::singleline(value)
                .desired_width(f32::INFINITY)
                .margin(Margin::symmetric(9, 7)),
        );
    });
}

fn choices(ui: &mut Ui, caption: &str, value: &mut String, choices: &[&str]) {
    ui.horizontal(|ui| {
        ui.add_sized([122., 32.], Label::new(caption));
        ui.add(
            TextEdit::singleline(value)
                .hint_text("직접 입력 또는 목록에서 복수 선택")
                .desired_width(350.),
        );
        ComboBox::from_id_salt(caption)
            .selected_text("목록 선택")
            .width(116.)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show_ui(ui, |ui| {
                for &choice in choices {
                    let selected = value.split(',').any(|part| part.trim() == choice);
                    if ui.selectable_label(selected, choice).clicked() {
                        options::toggle(value, choice);
                    }
                }
            });
    });
}

fn import_image(path: std::path::PathBuf) -> Result<Vec<u8>, image::ImageError> {
    let img = image::open(path)?;
    let img = if img.width() > 1280 || img.height() > 1280 {
        img.thumbnail(1280, 1280)
    } else {
        img
    };
    let mut bytes = std::io::Cursor::new(Vec::new());
    img.write_to(&mut bytes, image::ImageFormat::Png)?;
    Ok(bytes.into_inner())
}

impl Editor {
    pub fn new(ctx: &Context, item: Item, db: &Store) -> Result<Self, Box<dyn std::error::Error>> {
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
            item,
            price,
            photo,
            preview,
            confirm: false,
            error: String::new(),
            link_filter: String::new(),
            source: String::new(),
            pending: None,
            imported: false,
        })
    }

    fn import_switch(&mut self, ui: &mut Ui) {
        if let Some(receiver) = &self.pending {
            match receiver.try_recv() {
                Ok(result) => {
                    self.pending = None;
                    match result {
                        Ok(data) => {
                            self.item.fill_specs(data);
                            self.imported = true;
                            self.source.clear();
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
        ui.horizontal(|ui| {
            ScrollArea::vertical()
                .id_salt("source")
                .max_width(472.)
                .max_height(58.)
                .show(ui, |ui| {
                    ui.add(
                        TextEdit::multiline(&mut self.source)
                            .desired_rows(2)
                            .desired_width(448.)
                            .hint_text("KeyLab DB 스위치 상세 링크 또는 영문 페이지 본문"),
                    );
                });
            if self.pending.is_some() {
                ui.spinner();
                ui.label("불러오는 중");
            } else if ui
                .add_enabled(!self.source.trim().is_empty(), primary("빈칸 자동 입력"))
                .clicked()
            {
                self.error.clear();
                self.imported = false;
                let input = self.source.clone();
                let ctx = ui.ctx().clone();
                let (sender, receiver) = std::sync::mpsc::channel();
                self.pending = Some(receiver);
                std::thread::spawn(move || {
                    let _ = sender.send(crate::switch_import::fetch(&input));
                    ctx.request_repaint();
                });
            }
        });
        if self.imported {
            ui.colored_label(
                VIOLET,
                "빈칸에 사양을 채웠습니다. 상세 사양과 추가 항목을 확인해 주세요.",
            );
        }
    }

    fn picture(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if let Some(tex) = &self.preview {
                let size = tex.resolution_vec2();
                ui.image((tex.id(), size * (88. / size.max_elem())))
                    .on_hover_ui(|ui| {
                        ui.image((tex.id(), size * (410. / size.max_elem())));
                    });
            }
            if ui
                .button(if self.preview.is_some() {
                    "사진 변경"
                } else {
                    "+ 사진 추가"
                })
                .clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("이미지", &["png", "jpg", "jpeg", "webp"])
                    .pick_file()
            {
                match import_image(path)
                    .and_then(|bytes| Ok((home::texture(ui.ctx(), "preview", &bytes)?, bytes)))
                {
                    Ok((tex, bytes)) => {
                        self.preview = Some(tex);
                        self.photo = Some(bytes);
                        self.error.clear();
                    }
                    Err(e) => self.error = format!("사진을 열 수 없습니다. {e}"),
                }
            }
            if self.photo.is_some() && ui.button("사진 제거").clicked() {
                self.photo = None;
                self.preview = None;
            }
            ui.label(
                RichText::new("PNG · JPG · WebP   /   최대 1,280 px로 저장")
                    .small()
                    .color(MUTED),
            );
        });
    }

    fn links(&mut self, ui: &mut Ui, items: &[Item]) {
        let it = &mut self.item;
        let board = it.category == Category::Keyboard;
        let target = if board {
            Category::Switch
        } else {
            Category::Keyboard
        };
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(if board {
                    "장착한 스위치"
                } else {
                    "장착한 키보드"
                })
                .font(home::bold(16.)),
            );
            if !board {
                ui.colored_label(VIOLET, format!("남은 수량 {}개", it.remaining()));
            }
        });
        let mut others: Vec<_> = items.iter().filter(|x| x.category == target).collect();
        if others.is_empty() {
            ui.label(format!(
                "{} 등록 후 장착 수량을 입력할 수 있습니다.",
                target.label()
            ));
            return;
        }
        if others.len() > 5 {
            ui.add(TextEdit::singleline(&mut self.link_filter).hint_text("장착 대상 검색"));
        }
        others.sort_by_key(|x| !it.mounted.contains_key(&x.id.unwrap()));
        for other in others.into_iter().filter(|x| x.matches(&self.link_filter)) {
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
                    if ui
                        .add(DragValue::new(&mut n).range(0..=limit).suffix("개"))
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
                        ui.colored_label(MUTED, format!("최대 {max}개"));
                    }
                })
            });
        }
    }

    fn form(&mut self, ui: &mut Ui, items: &[Item], groups: &[(Category, String)]) {
        if self.item.id.is_none() {
            ui.horizontal(|ui| {
                for cat in Category::ALL {
                    if ui
                        .selectable_label(self.item.category == cat, cat.label())
                        .clicked()
                        && cat != self.item.category
                    {
                        let i = &mut self.item;
                        self.pending = None;
                        self.imported = false;
                        self.source.clear();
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
        if self.item.category == Category::Switch {
            self.import_switch(ui);
        }
        self.picture(ui);
        let i = &mut self.item;
        let cat = i.category;
        ui.horizontal(|ui| {
            ui.label("하위 카테고리");
            ui.add(
                TextEdit::singleline(&mut i.subgroup)
                    .desired_width(285.)
                    .hint_text("새 이름 입력 후 저장하면 추가됩니다"),
            );
            ComboBox::from_id_salt("subgroup")
                .selected_text("등록된 분류")
                .width(135.)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut i.subgroup, String::new(), "미분류");
                    for (_, group) in groups.iter().filter(|(c, _)| *c == cat) {
                        ui.selectable_value(&mut i.subgroup, group.clone(), group);
                    }
                });
        });
        ui.columns(2, |cols| {
            field(&mut cols[0], "품목명 *", &mut i.name);
            field(
                &mut cols[1],
                if cat == Category::Artisan {
                    "작가 / 메이커"
                } else {
                    "제조사"
                },
                &mut i.maker,
            );
        });
        ui.collapsing("상세 사양 및 튜닝", |ui| {
            ui.columns(2, |cols| {
                let (a, b) = cat.fields();
                field(&mut cols[0], a, &mut i.spec);
                field(&mut cols[1], b, &mut i.variant);
            });
            if cat == Category::Switch {
                ui.columns(2, |cols| {
                    field(&mut cols[0], "바닥압 (gf)", &mut i.bottom_out);
                    cols[1].checkbox(&mut i.custom, "커스텀 스위치");
                });
            }
            if cat == Category::Keyboard {
                ui.columns(2, |cols| {
                    field(&mut cols[0], "장착 키캡", &mut i.keycaps);
                    cols[1].checkbox(&mut i.custom, "커스텀 키보드");
                });
                ui.horizontal(|ui| {
                    ui.label("연결 모드");
                    let mut tri = i.modes == [true; 3];
                    if ui.checkbox(&mut tri, "트라이모드").changed() {
                        i.modes = [tri; 3];
                    }
                    ui.separator();
                    for (value, mode) in i.modes.iter_mut().zip(MODES) {
                        ui.checkbox(value, mode);
                    }
                });
                choices(ui, "결합 방식", &mut i.mount, options::MOUNTS);
                choices(ui, "폼 및 하우징 튜닝", &mut i.tuning, options::TUNING);
                choices(ui, "보강판", &mut i.plate, options::PLATES);
            }
        });
        ui.columns(2, |cols| {
            field(
                &mut cols[0],
                if cat == Category::Artisan {
                    "보관함 / 장착 위치"
                } else {
                    "보관 위치"
                },
                &mut i.location,
            );
            field(&mut cols[1], "구매처 / 입수 경로", &mut i.seller);
        });
        ui.horizontal(|ui| {
            if cat != Category::Keyboard {
                ui.label("보유 수량");
                ui.add(DragValue::new(&mut i.quantity).range(1..=999999));
            }
            ui.label("총 구매가");
            ui.add(
                TextEdit::singleline(&mut self.price)
                    .desired_width(128.)
                    .hint_text("미입력"),
            );
            ComboBox::from_id_salt("currency")
                .width(86.)
                .selected_text("통화")
                .show_ui(ui, |ui| {
                    for code in ["KRW", "USD", "CNY", "JPY", "EUR", "GBP", "TWD", "HKD"] {
                        ui.selectable_value(&mut i.currency, code.to_string(), code);
                    }
                });
            ui.add(
                TextEdit::singleline(&mut i.currency)
                    .desired_width(56.)
                    .char_limit(3),
            )
            .on_hover_text("세 글자 통화 코드 직접 입력");
        });
        if matches!(cat, Category::Keyboard | Category::Switch) {
            let label = if cat == Category::Keyboard {
                "스위치 장착"
            } else {
                "키보드별 장착 수량"
            };
            ui.collapsing(
                format!(
                    "{}  ·  {}개 장착 중",
                    label,
                    i.mounted.values().sum::<i64>()
                ),
                |ui| self.links(ui, items),
            );
        }
        field(ui, "메모", &mut self.item.notes);
        let mut remove = None;
        for (index, (label, value)) in self.item.extra.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.add(
                    TextEdit::singleline(label)
                        .desired_width(180.)
                        .hint_text("항목명"),
                );
                ui.add(
                    TextEdit::singleline(value)
                        .desired_width(320.)
                        .hint_text("값"),
                );
                if ui.button("제거").clicked() {
                    remove = Some(index);
                }
            });
        }
        if let Some(index) = remove {
            self.item.extra.remove(index);
        }
        if ui.button("+ 사용자 항목 추가").clicked() {
            self.item.extra.push(Default::default());
        }
    }

    pub fn show(
        &mut self,
        ctx: &Context,
        items: &[Item],
        groups: &[(Category, String)],
        store: &mut Store,
    ) -> Option<Outcome> {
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
                let title = if self.item.id.is_some() {
                    format!("{} 정보 수정", self.item.category.label())
                } else {
                    "소장품 등록".into()
                };
                ui.heading(title);
                ScrollArea::vertical()
                    .id_salt("form")
                    .max_height(ctx.content_rect().height() - 225.)
                    .show(ui, |ui| self.form(ui, items, groups));
                ui.separator();
                if !self.error.is_empty() {
                    ui.colored_label(Color32::DARK_RED, &self.error);
                }
                ui.horizontal(|ui| {
                    if let Some(id) = self.item.id {
                        if self.confirm {
                            if ui
                                .button(RichText::new("삭제 확정").color(Color32::DARK_RED))
                                .clicked()
                            {
                                match store.delete(id) {
                                    Ok(()) => result = Some(Outcome::Deleted),
                                    Err(e) => self.error = e.to_string(),
                                }
                            }
                            if ui.button("유지").clicked() {
                                self.confirm = false;
                            }
                        } else if ui.button("삭제").clicked() {
                            self.confirm = true;
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add_enabled(self.pending.is_none(), primary("저장"))
                            .clicked()
                        {
                            self.item.name = self.item.name.trim().into();
                            self.item.subgroup = self.item.subgroup.trim().into();
                            self.item.currency.make_ascii_uppercase();
                            let saved = parse_price(&self.price).and_then(|price| {
                                self.item.price = price;
                                store
                                    .save(&self.item, self.photo.as_deref())
                                    .map_err(|e| e.to_string())
                            });
                            match saved {
                                Ok(_) => result = Some(Outcome::Saved),
                                Err(e) => self.error = e,
                            }
                        }
                        if ui.button("취소").clicked() {
                            result = Some(Outcome::Cancel);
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
