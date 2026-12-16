use crate::{
    Category, Item, Store, editor,
    home::{Art, INK, LINE, MUTED, VIOLET, bold},
    i18n::{self, tr},
    money,
};
use eframe::egui::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum View {
    Grid,
    Thumbnails,
    #[default]
    #[serde(other)]
    Details,
}
pub struct Photos<'a> {
    pub cache: &'a mut HashMap<i64, Option<TextureHandle>>,
    pub store: &'a Store,
    pub art: &'a Art,
}
impl Photos<'_> {
    pub fn paint(&mut self, ui: &Ui, item: &Item, rect: Rect) {
        if !ui.is_rect_visible(rect) {
            return;
        }
        let id = item.id.unwrap();
        let texture = self.cache.entry(id).or_insert_with(|| {
            let bytes = self.store.photo(id).ok()??;
            let img = image::load_from_memory(&bytes)
                .ok()?
                .thumbnail(512, 384)
                .into_rgba8();
            let buf = ColorImage::from_rgba_unmultiplied(
                [img.width() as usize, img.height() as usize],
                img.as_raw(),
            );
            Some(
                ui.ctx()
                    .load_texture(format!("photo{id}"), buf, TextureOptions::LINEAR),
            )
        });
        if let Some(tex) = texture {
            let size = tex.resolution_vec2();
            let fit = (rect.size() / size).min_elem();
            ui.painter().image(
                tex.id(),
                Rect::from_center_size(rect.center(), size * fit),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            );
        } else {
            self.art.icon(
                ui.painter(),
                item.category,
                rect.center(),
                rect.width().min(rect.height() * 1.1),
            );
        }
    }
}

pub enum Open {
    View(Item),
    Edit(Item),
}

pub fn toolbar(ui: &mut Ui, view: &mut View, items: &[&Item]) -> Option<Open> {
    let mut action = None;
    ui.horizontal_wrapped(|ui| {
        for (mode, key) in [
            (View::Grid, "그리드"),
            (View::Thumbnails, "섬네일"),
            (View::Details, "디테일"),
        ] {
            ui.selectable_value(view, mode, tr(key));
        }
        ui.separator();
        ui.colored_label(MUTED, i18n::count(items.len()));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ComboBox::from_id_salt("find-record")
                .width(175.)
                .selected_text(tr("등록 내역에서 찾기"))
                .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
                .show_ui(ui, |ui| {
                    ui.set_width(320.);
                    let query = editor::filter_box(ui);
                    let mut found = false;
                    for &item in items.iter().filter(|i| i.matches(&query)) {
                        found = true;
                        if ui
                            .selectable_label(
                                false,
                                format!("{}  ·  {}  #{}", item.name, item.maker, item.id.unwrap()),
                            )
                            .clicked()
                        {
                            action = Some(Open::View(item.clone()));
                            ui.close();
                        }
                    }
                    if !found {
                        ui.label(tr("검색 결과 없음"));
                    }
                });
        });
    });
    action
}

fn price(item: &Item) -> String {
    item.price
        .map(|p| format!("{} {}", item.currency, money(p.into())))
        .unwrap_or_else(|| "—".into())
}

fn actions(ui: &mut Ui, item: &Item, action: &mut Option<Open>) {
    if ui.button(tr("보기")).clicked() {
        *action = Some(Open::View(item.clone()));
    }
    if ui.button(tr("수정")).clicked() {
        *action = Some(Open::Edit(item.clone()));
    }
}

pub fn grid(ui: &mut Ui, items: &[&Item]) -> Option<Open> {
    let mut action = None;
    ScrollArea::both().id_salt("grid").show(ui, |ui| {
        let width = (ui.available_width() - 208.).max(640.);
        let widths = [
            width * 0.28,
            width * 0.18,
            width * 0.16,
            width * 0.16,
            width * 0.22,
        ];
        Frame::new()
            .inner_margin(8)
            .fill(Color32::from_rgb(235, 231, 251))
            .corner_radius(9)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (key, w) in ["품목명", "제조사", "분류", "잔여 / 보유", "총 구매가"]
                        .into_iter()
                        .zip(widths)
                    {
                        ui.add_sized(
                            [w, 24.],
                            Label::new(RichText::new(tr(key)).font(bold(14.))).truncate(),
                        );
                    }
                    ui.add_sized([140., 24.], Label::new(tr("작업")));
                });
            });
        ui.spacing_mut().item_spacing.y = 3.;
        for &item in items {
            ui.push_id(item.id, |ui| {
                Frame::new()
                    .inner_margin(8)
                    .fill(Color32::WHITE)
                    .corner_radius(8)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let stock = if matches!(
                                item.category,
                                Category::Switch | Category::Accessory
                            ) {
                                format!("{} / {}", item.remaining(), item.quantity)
                            } else {
                                item.quantity.to_string()
                            };
                            let amount = price(item);
                            for (n, (s, w)) in [
                                item.name.as_str(),
                                item.maker.as_str(),
                                tr(item.category.label()),
                                &stock,
                                &amount,
                            ]
                            .into_iter()
                            .zip(widths)
                            .enumerate()
                            {
                                let label = if n == 0 {
                                    RichText::new(s).font(bold(15.)).color(VIOLET)
                                } else {
                                    RichText::new(s)
                                };
                                if ui
                                    .add_sized(
                                        [w, 32.],
                                        Label::new(label).truncate().sense(Sense::click()),
                                    )
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    action = Some(Open::View(item.clone()));
                                }
                            }
                            actions(ui, item, &mut action);
                        });
                    });
            });
        }
    });
    action
}

pub fn thumbnails(ui: &mut Ui, items: &[&Item], photos: &mut Photos<'_>) -> Option<Open> {
    let mut action = None;
    let columns = (ui.available_width() / 246.).floor().max(1.) as usize;
    ScrollArea::vertical().id_salt("tiles").show(ui, |ui| {
        for row in items.chunks(columns) {
            ui.columns(columns, |cols| {
                for (ui, &item) in cols.iter_mut().zip(row) {
                    ui.push_id(item.id, |ui| {
                        Frame::new()
                            .fill(Color32::WHITE)
                            .corner_radius(14)
                            .stroke(Stroke::new(1., LINE))
                            .inner_margin(14)
                            .show(ui, |ui| {
                                let width = ui.available_width();
                                let (rect, response) =
                                    ui.allocate_exact_size(vec2(width, 142.), Sense::click());
                                if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                    action = Some(Open::View(item.clone()));
                                }
                                photos.paint(ui, item, rect);
                                if ui
                                    .add(
                                        Label::new(
                                            RichText::new(&item.name).font(bold(18.)).color(INK),
                                        )
                                        .truncate()
                                        .sense(Sense::click()),
                                    )
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    action = Some(Open::View(item.clone()));
                                }
                                let info = [tr(item.category.label()), &item.maker]
                                    .into_iter()
                                    .filter(|s| !s.is_empty())
                                    .collect::<Vec<_>>()
                                    .join(" · ");
                                ui.add(Label::new(RichText::new(info).color(MUTED)).truncate());
                                ui.horizontal(|ui| {
                                    actions(ui, item, &mut action);
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.add(
                                            Label::new(RichText::new(price(item)).color(VIOLET))
                                                .truncate(),
                                        );
                                    });
                                });
                            });
                    });
                }
            });
        }
    });
    action
}
