#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod autosync;
mod drive;
mod editor;
mod gallery;
mod home;
mod i18n;
mod manual_switch;
use i18n::tr;
mod model;
mod options;
mod photo;
mod prebuilt;
mod report;
mod settings;
mod setup;
mod sheet_import;
mod sheet_photos;
mod sheet_plan;
mod snapshot;
mod snapshot_import;
mod store;
mod switch_import;
#[cfg(test)]
mod tests;
mod transfer;
mod update;
mod views;
mod xlsx;

use editor::{Editor, Outcome};
use eframe::egui::*;
use home::{Action, Art, LINE, MUTED, VIOLET, bold};
use model::{Category, Item, money};
use std::collections::{BTreeMap, HashMap};
use store::Store;

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Home,
    List(Option<Category>),
    Purchases,
}

fn purchase_totals<'a>(items: &[&'a Item]) -> BTreeMap<&'a str, i128> {
    let mut totals = BTreeMap::new();
    for item in items {
        if let Some(price) = item.price {
            let total = totals.entry(item.currency.as_str()).or_default();
            if !item.disposed() {
                *total += i128::from(price);
            }
        }
    }
    totals
}

struct App {
    restart: std::sync::mpsc::Sender<update::Staged>,
    settings: settings::Settings,
    pref: settings::Preferences,
    art: Art,
    store: Store,
    items: Vec<Item>,
    groups: Vec<(Category, String)>,
    page: Page,
    editor: Option<Editor>,
    photos: HashMap<i64, Option<TextureHandle>>,
    query: String,
    subgroup: String,
    spec_filter: String,
    disposal_filter: Option<bool>,
    focus: bool,
    error: String,
}
impl App {
    fn new(
        ctx: &Context,
        restart: std::sync::mpsc::Sender<update::Staged>,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let mut store = Store::open().map_err(|e| e.to_string())?;
        let pref = settings::Preferences::load(&store);
        pref.language.activate();
        home::theme(ctx);
        let mut settings = settings::Settings::default();
        if pref.check_updates {
            settings.updater.check(ctx);
        }
        if !pref.tutorial_seen {
            settings.start_tutorial(&pref);
        }
        let mut error = store
            .0
            .query_row(
                "SELECT value FROM preferences WHERE key='exit_error'",
                [],
                |r| r.get::<_, String>(0),
            )
            .map(|msg| format!("{} · {}", tr("지난 종료 시 동기화 실패"), tr(&msg)))
            .unwrap_or_default();
        if !error.is_empty() {
            let _ = store
                .0
                .execute("DELETE FROM preferences WHERE key='exit_error'", []);
        }
        if pref.sync_enabled {
            match autosync::sync(&mut store, &pref.folder) {
                Ok(msg) => settings.status = msg,
                Err(msg) => {
                    settings.status = msg.clone();
                    error = format!("{} · {}", tr("Drive 동기화 보류"), tr(&msg));
                }
            }
        }
        Ok(Self {
            restart,
            settings,
            art: Art::load(ctx)?,
            items: store.load_collection().map_err(|e| e.to_string())?,
            groups: store.groups().map_err(|e| e.to_string())?,
            page: if pref.start_list {
                Page::List(None)
            } else {
                Page::Home
            },
            pref,
            store,
            editor: None,
            photos: HashMap::new(),
            query: String::new(),
            subgroup: String::new(),
            spec_filter: String::new(),
            disposal_filter: None,
            focus: false,
            error,
        })
    }

    fn edit(&mut self, ctx: &Context, item: Item) {
        let mut item = item;
        if item.id.is_none() {
            item.currency.clone_from(&self.pref.currency);
        }
        match Editor::new(ctx, item, &self.store, &self.items) {
            Ok(mut editor) => {
                editor.options = self.pref.snapshot;
                editor.signature = self.pref.signature.clone();
                editor.auto_photo = self.pref.auto_photo;
                self.editor = Some(editor);
            }
            Err(e) => self.error = e.to_string(),
        }
    }

    fn navigate(&mut self, ctx: &Context, action: Action) {
        if matches!(action, Action::Settings) {
            self.settings.open = true;
            return;
        }
        self.subgroup.clear();
        self.spec_filter.clear();
        self.disposal_filter = None;
        self.query.clear();
        self.focus = matches!(action, Action::Search);
        match action {
            Action::Go(page) => self.page = page,
            Action::Settings => {}
            Action::Search => self.page = Page::List(None),
            Action::Add => {
                let cat = if let Page::List(Some(c)) = self.page {
                    c
                } else {
                    Category::Keyboard
                };
                self.edit(ctx, Item::new(cat));
            }
        }
    }

    fn collection(&mut self, ui: &mut Ui) {
        let purchases = self.page == Page::Purchases;
        let cat = if let Page::List(c) = self.page {
            c
        } else {
            None
        };
        let stock_rect = ui
            .horizontal(|ui| {
                ui.heading(if purchases {
                    tr("구매 내역")
                } else {
                    tr("내 컬렉션")
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(editor::primary(tr("+ 소장품 등록"))).clicked() {
                        self.edit(ui.ctx(), Item::new(cat.unwrap_or_default()));
                    }
                    let search = crate::home::input(
                        ui,
                        TextEdit::singleline(&mut self.query)
                            .desired_width(245.)
                            .hint_text(tr("이름, 제조사, 배열, 타입 검색"))
                            .margin(Margin::symmetric(10, 8)),
                    );
                    if self.focus {
                        search.request_focus();
                        self.focus = false;
                    }
                    ui.available_rect_before_wrap()
                })
                .inner
            })
            .inner;
        let choices = if let Some(c @ (Category::Keyboard | Category::Switch)) = cat {
            let choices: BTreeMap<_, _> = self
                .items
                .iter()
                .filter(|i| i.category == c)
                .map(|i| (i.filter_spec(), i))
                .filter(|(s, _)| !s.is_empty())
                .collect();
            if !choices.contains_key(self.spec_filter.as_str()) {
                self.spec_filter.clear();
            }
            choices
        } else {
            BTreeMap::new()
        };
        let index: BTreeMap<_, _> = self.items.iter().map(|i| (i.id.unwrap(), i)).collect();
        let query = self.query.trim().to_lowercase();
        let mut filtered: Vec<_> = self
            .items
            .iter()
            .filter(|i| {
                cat.is_none_or(|c| i.category == c)
                    && self
                        .disposal_filter
                        .is_none_or(|state| state == i.disposed())
                    && (!purchases
                        || i.price.is_some()
                        || i.disposed()
                        || !i.purchase_date.is_empty())
                    && (self.subgroup.is_empty() || self.subgroup == i.subgroup)
                    && (self.spec_filter.is_empty() || self.spec_filter == i.filter_spec())
                    && (i.matches(&self.query)
                        || tr(i.category.label()).to_lowercase().contains(&query)
                        || i.cap_links.iter().any(|id| index[id].matches(&self.query))
                        || i.mounted
                            .keys()
                            .chain(i.pending_boards.iter())
                            .chain(i.pending_switch_id.iter())
                            .any(|id| index[id].matches(&self.query)))
            })
            .collect();
        if matches!(cat, Some(Category::Switch | Category::Accessory)) {
            let total: i64 = filtered.iter().map(|i| i.quantity).sum();
            let left: i64 = filtered.iter().map(|i| i.remaining()).sum();
            let mut stock = ui.new_child(
                UiBuilder::new()
                    .max_rect(stock_rect)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            let label = i18n::stock(total, left);
            stock
                .add(Label::new(RichText::new(&label).color(VIOLET)).truncate())
                .on_hover_text(label);
        }
        if purchases {
            filtered.sort_by(|a, b| b.purchase_date.cmp(&a.purchase_date));
        }
        if purchases && !self.pref.hide_purchase_totals {
            let totals = purchase_totals(&filtered);
            ui.horizontal_wrapped(|ui| {
                if !totals.is_empty() {
                    ui.label(tr("보유 품목 구매가 합계"));
                }
                for (code, total) in totals {
                    ui.label(
                        RichText::new(format!("{code} {}   ", money(total)))
                            .font(bold(20.))
                            .color(VIOLET),
                    );
                }
            });
        }
        ui.add_space(8.);
        if let Some(action) = views::toolbar(ui, &mut self.pref.view, &filtered, |ui| {
            ComboBox::from_id_salt("status-filter")
                .width(98.)
                .truncate()
                .selected_text(tr(match self.disposal_filter {
                    None => "전체 상태",
                    Some(true) => "처분중",
                    Some(false) => "보유중",
                }))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.disposal_filter, None, tr("전체 상태"));
                    ui.selectable_value(&mut self.disposal_filter, Some(false), tr("보유중"));
                    ui.selectable_value(&mut self.disposal_filter, Some(true), tr("처분중"));
                });
            if purchases {
                return;
            }
            ComboBox::from_id_salt("category-filter")
                .height(286.)
                .width(116.)
                .truncate()
                .selected_text(tr(cat.map_or("전체 분류", Category::label)))
                .show_ui(ui, |ui| {
                    for value in std::iter::once(None).chain(Category::ALL.map(Some)) {
                        if ui
                            .selectable_label(
                                cat == value,
                                tr(value.map_or("전체 분류", Category::label)),
                            )
                            .clicked()
                        {
                            self.page = Page::List(value);
                            self.subgroup.clear();
                            self.spec_filter.clear();
                        }
                    }
                });
            if let Some(c) = cat
                && !choices.is_empty()
            {
                let all = tr(if c == Category::Keyboard {
                    "모든 배열"
                } else {
                    "모든 스위치 타입"
                });
                ComboBox::from_id_salt(("spec-filter", c as u8))
                    .width(128.)
                    .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
                    .truncate()
                    .selected_text(if self.spec_filter.is_empty() {
                        all
                    } else {
                        self.spec_filter.as_str()
                    })
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_value(&mut self.spec_filter, String::new(), all)
                            .clicked()
                        {
                            ui.close();
                        }
                        let q = editor::filter_box(ui);
                        for (option, item) in choices {
                            if !q.is_empty()
                                && !item.spec_keywords().contains(&q)
                                && !option.to_lowercase().contains(&q)
                            {
                                continue;
                            }
                            if ui
                                .selectable_value(&mut self.spec_filter, option.to_owned(), option)
                                .clicked()
                            {
                                ui.close();
                            }
                        }
                    });
            }
            if let Some(cat) = cat
                && self.groups.iter().any(|(c, _)| *c == cat)
            {
                let all = tr("모든 하위 분류");
                ComboBox::from_id_salt("group-filter")
                    .width(126.)
                    .truncate()
                    .selected_text(if self.subgroup.is_empty() {
                        all
                    } else {
                        &self.subgroup
                    })
                    .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_value(&mut self.subgroup, String::new(), all)
                            .clicked()
                        {
                            ui.close();
                        }
                        let q = editor::filter_box(ui);
                        for (_, group) in self
                            .groups
                            .iter()
                            .filter(|(c, g)| *c == cat && g.to_lowercase().contains(&q))
                        {
                            if ui
                                .selectable_value(&mut self.subgroup, group.clone(), group)
                                .clicked()
                            {
                                ui.close();
                            }
                        }
                    });
            }
        }) {
            self.open_item(ui.ctx(), action);
            return;
        }
        if filtered.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(72.);
                let (rect, _) = ui.allocate_exact_size(vec2(160., 144.), Sense::hover());
                self.art
                    .icon(ui.painter(), cat.unwrap_or_default(), rect.center(), 160.);
                let filtering = !self.query.is_empty()
                    || !self.subgroup.is_empty()
                    || !self.spec_filter.is_empty()
                    || self.disposal_filter.is_some();
                ui.heading(if filtering {
                    tr("검색 결과가 없습니다")
                } else if purchases {
                    tr("구매 또는 처분 내역이 없습니다")
                } else {
                    tr("아직 등록된 소장품이 없습니다")
                });
                if filtering {
                    if ui.button(tr("필터 초기화")).clicked() {
                        self.disposal_filter = None;
                        self.query.clear();
                        self.subgroup.clear();
                        self.spec_filter.clear();
                    }
                } else if ui.add(editor::primary(tr("+ 소장품 등록"))).clicked() {
                    self.edit(ui.ctx(), Item::new(cat.unwrap_or_default()));
                }
            });
            return;
        }
        let mut photos = views::Photos {
            cache: &mut self.photos,
            store: &self.store,
            art: &self.art,
        };
        if self.pref.view != views::View::Details {
            let action = if self.pref.view == views::View::Grid {
                views::grid(ui, &filtered, &mut photos)
            } else {
                views::thumbnails(ui, &filtered, &mut photos)
            };
            if let Some(action) = action {
                self.open_item(ui.ctx(), action);
            }
            return;
        }
        let mut selected = None;
        ScrollArea::vertical().id_salt("records").show(ui, |ui| {
            for item in filtered {
                let id = item.id.unwrap();
                ui.push_id(id, |ui| {
                    Frame::new()
                        .fill(Color32::WHITE)
                        .stroke(Stroke::new(1., LINE))
                        .corner_radius(14)
                        .inner_margin(16)
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let (r, photo) =
                                    ui.allocate_exact_size(vec2(92., 80.), Sense::click());
                                if photo.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                    selected = Some(views::Open::View(item.clone()));
                                }
                                photos.paint(ui, item, r);
                                let width = ui.available_width();
                                ui.vertical(|ui| {
                                    ui.set_width(width - 268.);
                                    ui.horizontal_wrapped(|ui| {
                                        if ui
                                            .add(
                                                Button::new(
                                                    RichText::new(&item.name).font(bold(19.)),
                                                )
                                                .frame(false),
                                            )
                                            .clicked()
                                        {
                                            selected = Some(views::Open::View(item.clone()));
                                        }
                                        ui.colored_label(VIOLET, tr(item.category.label()));
                                        if item.disposed() {
                                            ui.colored_label(Color32::DARK_RED, tr("처분중"));
                                        }
                                        if item.pending_switch_id.is_some()
                                            || !item.pending_boards.is_empty()
                                        {
                                            ui.colored_label(MUTED, tr("장착 수량 미입력"));
                                        }
                                        if !item.subgroup.is_empty() {
                                            ui.colored_label(VIOLET, &item.subgroup);
                                        }
                                    });
                                    let mut meta = vec![format!("#{id}")];
                                    if item.custom {
                                        meta.push(tr("커스텀").into());
                                    }
                                    for s in [&item.maker, &item.spec, &item.location] {
                                        if !s.is_empty() {
                                            meta.push(s.clone());
                                        }
                                    }
                                    if matches!(
                                        item.category,
                                        Category::Switch | Category::Accessory
                                    ) {
                                        meta.push(i18n::stock(item.quantity, item.remaining()));
                                    } else if item.quantity > 1 {
                                        meta.push(format!("{}{}", item.quantity, tr("개")));
                                    }
                                    if purchases && !item.seller.is_empty() {
                                        meta.push(item.seller.clone());
                                    }
                                    if !item.purchase_date.is_empty() {
                                        meta.push(item.purchase_date.clone());
                                    }
                                    ui.colored_label(MUTED, meta.join("  ·  "));
                                    if !item.cap_links.is_empty() {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label(if item.category == Category::Keycaps {
                                                tr("장착 키보드")
                                            } else {
                                                tr("장착 키캡")
                                            });
                                            for other in &item.cap_links {
                                                let target = index[other];
                                                if ui
                                                    .link(format!("{} (#{other})", target.name))
                                                    .clicked()
                                                {
                                                    selected =
                                                        Some(views::Open::View(target.clone()));
                                                }
                                            }
                                        });
                                    }
                                    if !item.mounted.is_empty() {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label(if item.category != Category::Keyboard {
                                                tr("장착 키보드")
                                            } else {
                                                tr("장착 부품")
                                            });
                                            for (other, n) in &item.mounted {
                                                let target = index[other];
                                                if ui
                                                    .link(format!(
                                                        "{} (#{other}) · {n}{}",
                                                        target.name,
                                                        tr("개")
                                                    ))
                                                    .clicked()
                                                {
                                                    selected =
                                                        Some(views::Open::View(target.clone()));
                                                }
                                            }
                                        });
                                    }
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.button(tr("수정")).clicked() {
                                        selected = Some(views::Open::Edit(item.clone()));
                                    }
                                    if ui.button(tr("보기")).clicked() {
                                        selected = Some(views::Open::View(item.clone()));
                                    }
                                    if let Some(price) = item.disposal_price {
                                        ui.label(format!(
                                            "{} {} {}",
                                            tr("처분 금액"),
                                            item.disposal_code(),
                                            money(price.into())
                                        ));
                                    }
                                    if let Some(price) = item.price {
                                        ui.label(format!(
                                            "{} {}",
                                            item.currency,
                                            money(price.into())
                                        ));
                                    }
                                });
                            });
                        });
                });
            }
        });
        if let Some(action) = selected {
            self.open_item(ui.ctx(), action);
        }
    }

    fn open_item(&mut self, ctx: &Context, action: views::Open) {
        let (item, read_only) = match action {
            views::Open::View(item) => (item, true),
            views::Open::Edit(item) => (item, false),
        };
        self.edit(ctx, item);
        if let Some(editor) = &mut self.editor {
            editor.read_only = read_only;
        }
    }

    fn screen(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let prior = self.pref.clone();
        self.pref.language.activate();
        let mut action = home::header(ui, self.page);
        if !self.settings.open
            && self.editor.is_none()
            && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::K))
        {
            action = Some(Action::Search);
        }
        if !self.error.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(Color32::DARK_RED, &self.error);
                if ui.button(tr("닫기")).clicked() {
                    self.error.clear();
                }
            });
        }
        if self.page == Page::Home {
            ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    action = home::landing(ui, &self.art, &self.items).or(action);
                });
        } else {
            let pad = home::margin(ui.available_width()) as i8;
            Frame::new()
                .inner_margin(Margin::symmetric(pad, 30))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 10.;
                    self.collection(ui);
                });
        }
        if let Some(a) = action
            && self.editor.is_none()
            && !self.settings.open
        {
            self.navigate(&ctx, a);
        }
        if self.settings.open
            && self
                .settings
                .show(&ctx, &mut self.pref, &self.items, &mut self.store)
        {
            self.reload();
            self.page = Page::Home;
        }
        if !prior.tutorial_seen && self.pref.tutorial_seen {
            self.page = if self.pref.start_list {
                Page::List(None)
            } else {
                Page::Home
            };
        }
        let mut show = None;
        if let Some(editor) = &mut self.editor {
            let outcome = editor.show(&ctx, &self.items, &self.groups, &mut self.store);
            self.pref.snapshot = editor.options;
            self.pref.signature.enabled = editor.signature.enabled;
            if let Some(target) = editor.navigate.take() {
                show = Some(target);
            }
            if let Some(result) = outcome {
                let id = editor.item.id;
                let cat = editor.item.category;
                if editor.from_view && !editor.read_only && !matches!(result, Outcome::Deleted) {
                    show = id;
                }
                self.editor = None;
                if !matches!(result, Outcome::Cancel) {
                    self.reload();
                    if id.is_none() {
                        self.disposal_filter = None;
                        self.page = Page::List(Some(cat));
                        self.query.clear();
                        self.subgroup.clear();
                        self.spec_filter.clear();
                    }
                }
            }
        }
        if let Some(id) = show
            && let Some(target) = self.items.iter().find(|x| x.id == Some(id)).cloned()
        {
            self.edit(&ctx, target);
            if let Some(editor) = &mut self.editor {
                editor.read_only = true;
            }
        }
        if self.pref.language != prior.language {
            self.pref.language.activate();
            home::theme(&ctx);
            ctx.request_repaint();
        }
        if self.pref != prior
            && let Err(e) = self.pref.save(&self.store)
        {
            self.error = e;
        }
        if let Some(staged) = self
            .settings
            .updater
            .tick(&ctx, !self.settings.open && self.editor.is_none())
        {
            let _ = self.restart.send(staged);
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    fn reload(&mut self) {
        self.photos.clear();
        match (self.store.load_collection(), self.store.groups()) {
            (Ok(items), Ok(groups)) => {
                self.items = items;
                self.groups = groups;
            }
            (Err(e), _) | (_, Err(e)) => self.error = e.to_string(),
        }
    }
}

impl eframe::App for App {
    fn on_exit(&mut self) {
        if self.pref.sync_enabled
            && let Err(message) = autosync::sync(&mut self.store, &self.pref.folder)
        {
            let _ = self.store.0.execute(
                "INSERT OR REPLACE INTO preferences VALUES ('exit_error',?)",
                [message],
            );
        }
    }
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        CentralPanel::default()
            .frame(Frame::new().fill(ui.visuals().panel_fill))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                self.screen(ui);
            });
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size([1280., 800.])
            .with_min_inner_size([860., 600.]),
        ..Default::default()
    };
    let (restart, pending) = std::sync::mpsc::channel();
    eframe::run_native(
        "Keyfolio",
        options,
        Box::new(move |cc| {
            let app = App::new(&cc.egui_ctx, restart).inspect_err(|e| {
                rfd::MessageDialog::new()
                    .set_title("Keyfolio")
                    .set_level(rfd::MessageLevel::Error)
                    .set_description(e.to_string())
                    .show();
            })?;
            Ok(Box::new(app))
        }),
    )?;
    if let Ok(staged) = pending.try_recv() {
        staged.restart();
    }
    Ok(())
}
