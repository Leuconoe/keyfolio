use crate::{
    Category, Item, Store, editor,
    home::{Art, INK, LINE, MUTED, VIOLET, bold},
    i18n::{self, tr},
    money,
};
use eframe::egui::{epaint::RectShape, *};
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
    fn texture(&mut self, ui: &Ui, item: &Item) -> Option<&TextureHandle> {
        let id = item.id.unwrap();
        self.cache
            .entry(id)
            .or_insert_with(|| {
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
            })
            .as_ref()
    }

    fn cover(&mut self, ui: &Ui, item: &Item, rect: Rect, radius: u8) -> bool {
        let Some(tex) = self.texture(ui, item) else {
            return false;
        };
        let uv = cover_uv(tex.resolution_vec2(), rect.size());
        ui.painter()
            .add(RectShape::filled(rect, radius, Color32::WHITE).with_texture(tex.id(), uv));
        true
    }

    pub fn paint(&mut self, ui: &Ui, item: &Item, rect: Rect) {
        if !ui.is_rect_visible(rect) {
            return;
        }
        if let Some(tex) = self.texture(ui, item) {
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

// 확대 후 프레임 밖으로 나가는 부분만 양쪽에서 같은 비율로 자른다.
pub(crate) fn cover_uv(image: Vec2, frame: Vec2) -> Rect {
    let scale = (frame / image).max_elem();
    Rect::from_center_size(pos2(0.5, 0.5), frame / (image * scale))
}

// 모든 카드에서 같은 세로 그라데이션을 늘려 쓰고 사진과 같은 모서리 반경으로 자른다.
fn shade(ctx: &Context) -> TextureHandle {
    let id = Id::unique("thumbnail-shade");
    if let Some(texture) = ctx.data(|data| data.get_temp::<TextureHandle>(id)) {
        return texture;
    }
    let pixels = (0..=255)
        .map(|row| {
            let alpha = match row {
                0..=60 => 0,
                61..=150 => (row - 60) * 2,
                _ => 180 + (row - 150) / 2,
            };
            Color32::from_rgba_unmultiplied(14, 9, 35, alpha as u8)
        })
        .collect();
    let texture = ctx.load_texture(
        "thumbnail-shade",
        ColorImage::new([1, 256], pixels),
        TextureOptions::LINEAR,
    );
    ctx.data_mut(|data| data.insert_temp(id, texture.clone()));
    texture
}

pub enum Open {
    View(Item),
    Edit(Item),
}

pub fn toolbar(
    ui: &mut Ui,
    view: &mut View,
    items: &[&Item],
    filters: impl FnOnce(&mut Ui),
) -> Option<Open> {
    let mut action = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.;
        if ui.available_width() < 1030. {
            ui.menu_button(tr("필터"), |ui| {
                ui.set_min_width(150.);
                filters(ui);
            });
        } else {
            filters(ui);
        }
        ui.separator();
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
                .truncate()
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

pub fn grid(ui: &mut Ui, items: &[&Item], photos: &mut Photos<'_>) -> Option<Open> {
    let mut action = None;
    ScrollArea::both().id_salt("grid").show(ui, |ui| {
        let preview = vec2(52., 38.);
        let width =
            (ui.available_width() - 208. - preview.x - 2. * ui.spacing().item_spacing.x - 100.)
                .max(580.);
        let widths = [
            width * 0.28,
            width * 0.18,
            width * 0.16,
            width * 0.16,
            width * 0.22,
            100.,
        ];
        Frame::new()
            .inner_margin(8)
            .fill(Color32::from_rgb(235, 231, 251))
            .corner_radius(9)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [preview.x, 24.],
                        Label::new(RichText::new(tr("사진")).font(bold(14.))).truncate(),
                    );
                    for (key, w) in [
                        "품목명",
                        "제조사",
                        "분류",
                        "잔여 / 보유",
                        "총 구매가",
                        "구매일자",
                    ]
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
                            let (rect, response) = ui.allocate_exact_size(preview, Sense::click());
                            if ui.is_rect_visible(rect) && !photos.cover(ui, item, rect, 6) {
                                photos.art.icon(
                                    ui.painter(),
                                    item.category,
                                    rect.center(),
                                    preview.y,
                                );
                            }
                            if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                action = Some(Open::View(item.clone()));
                            }
                            let stock = if matches!(
                                item.category,
                                Category::Switch | Category::Accessory
                            ) {
                                format!("{} / {}", item.remaining(), item.quantity)
                            } else {
                                item.quantity.to_string()
                            };
                            let amount = price(item);
                            let category = if item.pending_switch_id.is_some()
                                || !item.pending_boards.is_empty()
                            {
                                tr("장착 수량 미입력").to_owned()
                            } else if item.disposed() {
                                format!("{} · {}", tr("처분중"), tr(item.category.label()))
                            } else {
                                tr(item.category.label()).into()
                            };
                            for (n, (s, w)) in [
                                item.name.as_str(),
                                item.maker.as_str(),
                                category.as_str(),
                                &stock,
                                &amount,
                                &item.purchase_date,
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

fn thumbnail(
    ui: &mut Ui,
    item: &Item,
    photos: &mut Photos<'_>,
    shade: TextureId,
    action: &mut Option<Open>,
) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 264.), Sense::click());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    if response.clicked() {
        *action = Some(Open::View(item.clone()));
    }

    let painter = ui.painter();
    painter.rect_filled(rect, 14, Color32::WHITE);
    let (title, meta, cost) = if photos.cover(ui, item, rect, 14) {
        painter.add(
            RectShape::filled(rect, 14, Color32::WHITE)
                .with_texture(shade, Rect::from_min_max(Pos2::ZERO, pos2(1., 1.))),
        );
        (Color32::WHITE, Color32::from_gray(230), Color32::WHITE)
    } else {
        photos.art.icon(
            painter,
            item.category,
            rect.center_top() + vec2(0., 79.),
            150.,
        );
        (INK, MUTED, VIOLET)
    };
    let stroke = if response.hovered() || response.has_focus() {
        Stroke::new(2., VIOLET)
    } else {
        Stroke::new(1., LINE)
    };
    painter.rect_stroke(rect, 14, stroke, StrokeKind::Inside);

    let mut caption = rect.shrink(14.);
    caption.set_top(rect.bottom() - 108.);
    let mut text = ui.new_child(
        UiBuilder::new()
            .max_rect(caption)
            .layout(Layout::top_down(Align::Min)),
    );
    text.spacing_mut().item_spacing.y = 6.;
    text.add(
        Label::new(RichText::new(&item.name).font(bold(18.)).color(title))
            .truncate()
            .selectable(false),
    );
    let info = [
        if item.disposed() {
            tr("처분중")
        } else if item.pending_switch_id.is_some() || !item.pending_boards.is_empty() {
            tr("장착 수량 미입력")
        } else {
            ""
        },
        tr(item.category.label()),
        &item.purchase_date,
        &item.maker,
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");
    text.add(
        Label::new(RichText::new(info).color(meta))
            .truncate()
            .selectable(false),
    );
    text.horizontal(|ui| {
        actions(ui, item, action);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(
                Label::new(RichText::new(price(item)).color(cost))
                    .truncate()
                    .selectable(false),
            );
        });
    });
}

pub fn thumbnails(ui: &mut Ui, items: &[&Item], photos: &mut Photos<'_>) -> Option<Open> {
    let mut action = None;
    let shade = shade(ui.ctx());
    let columns = (ui.available_width() / 246.).floor().max(1.) as usize;
    ScrollArea::vertical().id_salt("tiles").show(ui, |ui| {
        for row in items.chunks(columns) {
            ui.columns(columns, |cols| {
                for (ui, &item) in cols.iter_mut().zip(row) {
                    ui.push_id(item.id, |ui| {
                        thumbnail(ui, item, photos, shade.id(), &mut action)
                    });
                }
            });
        }
    });
    action
}

#[test]
fn cover_crops_only_the_long_axis_and_keeps_the_center() {
    let frame = vec2(300., 200.);
    assert_eq!(
        cover_uv(vec2(600., 200.), frame),
        Rect::from_min_max(pos2(0.25, 0.), pos2(0.75, 1.))
    );
    assert_eq!(
        cover_uv(vec2(150., 400.), frame),
        Rect::from_min_max(pos2(0., 0.375), pos2(1., 0.625))
    );
    assert_eq!(
        cover_uv(vec2(600., 400.), frame),
        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.))
    );
}
