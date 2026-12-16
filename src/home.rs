use crate::i18n::{self, tr};
use crate::{
    Page,
    model::{Category, Item},
};
use eframe::egui::*;

pub const INK: Color32 = Color32::from_rgb(32, 27, 53);
pub const MUTED: Color32 = Color32::from_rgb(104, 99, 125);
pub const VIOLET: Color32 = Color32::from_rgb(103, 64, 219);
pub const LINE: Color32 = Color32::from_rgb(228, 226, 238);
const INPUT_BORDER: Color32 = Color32::BLACK;
const PAPER: Color32 = Color32::from_rgb(250, 249, 253);
const WHITE: Color32 = Color32::WHITE;
const LAVENDER: Color32 = Color32::from_rgb(233, 225, 251);

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

/// TextEdit uses the selection stroke on focus. DragValue switches between
/// a button and a text edit, so both must keep the same permanent border.
pub fn input(ui: &mut Ui, widget: impl Widget) -> Response {
    let original = ui.style().clone();
    let v = ui.visuals_mut();
    let border = Stroke::new(1., INPUT_BORDER);
    v.selection.stroke = border;
    for state in [
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        state.bg_stroke = border;
        state.expansion = 0.;
    }
    let response = ui.add(widget);
    ui.set_style(original);
    response
}
pub fn theme(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    for (name, data) in [
        (
            "body",
            include_bytes!("../assets/Pretendard-Medium.ttf").as_slice(),
        ),
        (
            "bold",
            include_bytes!("../assets/Pretendard-ExtraBold.ttf").as_slice(),
        ),
    ] {
        fonts
            .font_data
            .insert(name.into(), FontData::from_static(data).into());
    }
    if let Some(bytes) = i18n::chinese_font() {
        fonts
            .font_data
            .insert("chinese".into(), FontData::from_static(bytes).into());
        fonts
            .families
            .get_mut(&FontFamily::Proportional)
            .unwrap()
            .push("chinese".into());
    }
    let regular = fonts.families.get_mut(&FontFamily::Proportional).unwrap();
    regular.insert(0, "body".into());
    let mut strong = regular.clone();
    strong.insert(0, "bold".into());
    fonts
        .families
        .insert(FontFamily::Name("bold".into()), strong);
    ctx.set_fonts(fonts);
    ctx.set_visuals(Visuals::light());
    ctx.global_style_mut(|s| {
        s.text_styles
            .insert(TextStyle::Body, FontId::proportional(15.));
        s.text_styles
            .insert(TextStyle::Button, FontId::proportional(15.));
        s.text_styles.insert(TextStyle::Heading, bold(24.));
        s.visuals.override_text_color = Some(INK);
        s.visuals.panel_fill = PAPER;
        s.visuals.selection.bg_fill = Color32::from_rgb(220, 211, 255);
        s.visuals.text_edit_bg_color = Some(WHITE);
        s.visuals.widgets.inactive.bg_stroke = Stroke::new(1., Color32::from_gray(155));
        s.visuals.widgets.hovered.bg_stroke = Stroke::new(1., Color32::from_gray(92));
        s.visuals.widgets.active.bg_stroke = Stroke::new(1., VIOLET);
        s.visuals.selection.stroke = Stroke::new(1., VIOLET);
        s.visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(241, 239, 249);
        s.visuals.widgets.hovered.weak_bg_fill = LAVENDER;
        s.spacing.item_spacing = vec2(8., 9.);
        s.spacing.button_padding = vec2(12., 8.);
        s.spacing.interact_size.y = 32.;
    });
}

pub fn texture(
    ctx: &Context,
    name: &str,
    bytes: &[u8],
) -> Result<TextureHandle, image::ImageError> {
    let src = image::load_from_memory(bytes)?;
    let src = if src.width() > 2048 || src.height() > 2048 {
        src.thumbnail(2048, 2048)
    } else {
        src
    }
    .into_rgba8();
    let img = ColorImage::from_rgba_unmultiplied(
        [src.width() as usize, src.height() as usize],
        src.as_raw(),
    );
    Ok(ctx.load_texture(name, img, TextureOptions::LINEAR))
}

pub struct Art {
    hero: TextureHandle,
    icons: TextureHandle,
}
impl Art {
    pub fn load(ctx: &Context) -> Result<Self, image::ImageError> {
        Ok(Self {
            hero: texture(ctx, "hero", include_bytes!("../assets/hero.png"))?,
            icons: texture(ctx, "icons", include_bytes!("../assets/categories.png"))?,
        })
    }
    pub fn icon(&self, p: &Painter, cat: Category, center: Pos2, width: f32) {
        let (l, r, ratio) = match cat {
            Category::Keyboard => (0., 477., 1.),
            Category::Switch => (480., 859., 0.76),
            Category::Keycaps => (865., 1312., 0.83),
            Category::Artisan => (1314., 1703., 0.8),
            Category::Accessory => (1706., 2172., 0.94),
        };
        let w = width * ratio;
        p.image(
            self.icons.id(),
            Rect::from_center_size(center, vec2(w, 396. * w / (r - l))),
            Rect::from_min_max(pos2(l / 2172., 184. / 724.), pos2(r / 2172., 580. / 724.)),
            WHITE,
        );
    }
}

#[derive(Clone, Copy)]
pub enum Action {
    Settings,
    Go(Page),
    Add,
    Search,
}

fn area(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}

fn hit(ui: &Ui, rect: Rect, key: &str) -> Response {
    ui.interact(rect, ui.scope_id().with(key), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
}

fn arrow(p: &Painter, c: Pos2, color: Color32, diagonal: bool) {
    let v = if diagonal {
        vec2(5., -5.)
    } else {
        vec2(7., 0.)
    };
    let n = vec2(-v.y, v.x);
    let s = Stroke::new(1.7, color);
    p.line_segment([c - v, c + v], s);
    p.line_segment([c + v, c + v * 0.22 + n * 0.78], s);
    p.line_segment([c + v, c + v * 0.22 - n * 0.78], s);
}

pub fn margin(width: f32) -> f32 {
    (width * 0.064).max((width - 1370.) / 2.)
}

pub fn header(ui: &mut Ui, page: Page) -> Option<Action> {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 76.), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 0, WHITE);
    let pad = margin(rect.width());
    let x = rect.left() + pad;
    let y = rect.center().y;
    let mut action = None;
    if hit(ui, area(x, y - 22., 145., 44.), "logo").clicked() {
        action = Some(Action::Go(Page::Home));
    }
    // Three raised keycaps form the mark.
    for (dx, dy, w) in [(0., -15., 14.), (17., -15., 14.), (0., 2., 31.)] {
        p.rect_filled(area(x + dx, y + dy, w, 14.), 4, VIOLET);
        p.rect_filled(
            area(x + dx + 1., y + dy, w - 2., 10.),
            3,
            Color32::from_rgb(140, 108, 246),
        );
    }
    p.text(
        pos2(x + 42., y),
        Align2::LEFT_CENTER,
        "Keyfolio",
        bold(26.),
        INK,
    );
    let compact = rect.width() < 1060.;
    let coffee = area(x + 156., y - 17., if compact { 36. } else { 142. }, 34.);
    let response = hit(ui, coffee, "support").on_hover_text(tr("커피 한잔 사주기 · 마플샵 열기"));
    p.rect_filled(
        coffee,
        10,
        if response.hovered() {
            LAVENDER
        } else {
            Color32::from_rgb(244, 240, 255)
        },
    );
    let c = coffee.left_center() + vec2(17., 2.);
    let stroke = Stroke::new(1.6, VIOLET);
    p.circle_stroke(c + vec2(7., -1.), 3.4, stroke);
    p.rect(
        Rect::from_center_size(c, vec2(13., 10.)),
        3,
        if response.hovered() {
            LAVENDER
        } else {
            Color32::from_rgb(244, 240, 255)
        },
        stroke,
        StrokeKind::Middle,
    );
    for a in [-3., 1.] {
        p.line_segment([c + vec2(a, -8.), c + vec2(a, -10.)], stroke);
    }
    p.line_segment([c + vec2(-8., 8.), c + vec2(8., 8.)], stroke);
    if !compact {
        p.text(
            coffee.center() + vec2(12., 0.),
            Align2::CENTER_CENTER,
            tr("커피 한잔 사주기"),
            bold(13.),
            VIOLET,
        );
    }
    if response.clicked() {
        ui.ctx().open_url(OpenUrl::new_tab(
            "https://marpple.shop/kr/gamza_chicken/membership/support",
        ));
    }
    for (offset, title, dest) in [
        (-110., tr("홈"), Page::Home),
        (-10., tr("내 컬렉션"), Page::List(None)),
        (105., tr("구매 내역"), Page::Purchases),
    ] {
        let c = pos2(rect.center().x + offset, y);
        let resp = hit(ui, Rect::from_center_size(c, vec2(94., 54.)), title);
        let active = std::mem::discriminant(&page) == std::mem::discriminant(&dest);
        let bounds = p.text(
            c,
            Align2::CENTER_CENTER,
            title,
            if active {
                bold(16.)
            } else {
                FontId::proportional(16.)
            },
            if active || resp.hovered() {
                VIOLET
            } else {
                MUTED
            },
        );
        if active {
            p.rect_filled(
                area(
                    bounds.left() - 6.,
                    rect.bottom() - 3.,
                    bounds.width() + 12.,
                    3.,
                ),
                2,
                VIOLET,
            );
        }
        if resp.clicked() {
            action = Some(Action::Go(dest));
        }
    }
    let right = rect.right() - pad - 52.;
    let center = pos2(right + 32., y);
    let button = hit(
        ui,
        Rect::from_center_size(center, vec2(40., 40.)),
        "settings",
    )
    .on_hover_text(tr("설정 및 이슈 리포트"));
    let color = if button.hovered() { VIOLET } else { MUTED };
    for (dy, dx) in [(-7., 4.), (0., -4.), (7., 3.)] {
        let c = center + vec2(0., dy);
        p.line_segment(
            [c - vec2(10., 0.), c + vec2(10., 0.)],
            Stroke::new(1.6, color),
        );
        p.circle(c + vec2(dx, 0.), 2.6, WHITE, Stroke::new(1.6, color));
    }
    if button.clicked() {
        action = Some(Action::Settings);
    }
    let resp = hit(ui, area(right - 168., y - 19., 168., 38.), "search");
    p.rect(
        area(right - 168., y - 19., 168., 38.),
        12,
        PAPER,
        Stroke::new(1., INPUT_BORDER),
        StrokeKind::Inside,
    );
    let c = pos2(right - 147., y - 1.);
    p.circle_stroke(c, 6., Stroke::new(1.6, MUTED));
    p.line_segment(
        [c + vec2(4., 4.), c + vec2(9., 9.)],
        Stroke::new(1.6, MUTED),
    );
    p.text(
        pos2(right - 128., y),
        Align2::LEFT_CENTER,
        tr("검색"),
        FontId::proportional(14.),
        MUTED,
    );
    p.text(
        pos2(right - 14., y),
        Align2::RIGHT_CENTER,
        if cfg!(target_os = "macos") {
            "Cmd + K"
        } else {
            "Ctrl + K"
        },
        FontId::proportional(12.),
        MUTED,
    );
    if resp.clicked() {
        action = Some(Action::Search);
    }
    action
}

// Fade the very edges into the full-width backdrop, independent of the window ratio.
fn hero_image(p: &Painter, rect: Rect, art: &Art) {
    let mut mesh = Mesh::with_texture(art.hero.id());
    for v in [0., 0.06, 0.95, 1.] {
        for u in [0., 0.033, 0.99, 1.] {
            let alpha = if u == 0. || u == 1. || v == 0. || v == 1. {
                0
            } else {
                255
            };
            mesh.vertices.push(epaint::Vertex {
                pos: rect.min + rect.size() * vec2(u, v),
                uv: pos2(u, v),
                color: Color32::from_white_alpha(alpha),
            });
        }
    }
    for i in [0, 1, 2, 4, 5, 6, 8, 9, 10] {
        mesh.add_triangle(i, i + 1, i + 4);
        mesh.add_triangle(i + 4, i + 1, i + 5);
    }
    p.add(mesh);
}

pub fn landing(ui: &mut Ui, art: &Art, items: &[Item]) -> Option<Action> {
    let w = ui.available_width();
    let pad = margin(w);
    let inner = w - pad * 2.;
    let s = (inner / 1140.).clamp(0.75, 1.2);
    let h = 472. * s;
    let (hero, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let x = hero.left() + pad;
    let y = hero.top();
    let p = ui.painter().clone();
    p.rect_filled(hero, 0, LAVENDER);
    let iw = (inner * 0.605).min(h * 1.46);
    let img = Rect::from_center_size(
        pos2(x + inner - iw * 0.47, hero.center().y),
        vec2(iw, iw / 1.5),
    );
    hero_image(&p, img, art);
    let left = |dy: f32| pos2(x, y + dy * s);
    p.rect_filled(area(x, y + 64. * s, 28. * s, 3. * s), 1, VIOLET);
    p.text(
        left(65.) + vec2(40. * s, 0.),
        Align2::LEFT_CENTER,
        "MY KEYBOARD ARCHIVE",
        bold(13. * s),
        VIOLET,
    );
    p.text(
        left(132.),
        Align2::LEFT_CENTER,
        tr("나만의 키보드"),
        bold(64. * s),
        INK,
    );
    let heading = p.text(
        left(205.),
        Align2::LEFT_CENTER,
        tr("컬렉션"),
        bold(64. * s),
        VIOLET,
    );
    for (dx, dy, a) in [(26., 194., 16.), (45., 178., 7.)] {
        let c = pos2(heading.right() + dx * s, left(dy).y);
        for i in 0..4 {
            let r = emath::Rot2::from_angle(i as f32 * std::f32::consts::FRAC_PI_2);
            let corner = c + r * vec2(a * s * 0.28, a * s * 0.28);
            p.add(Shape::convex_polygon(
                vec![c, c + r * vec2(a * s, 0.), corner, c + r * vec2(0., a * s)],
                VIOLET,
                Stroke::NONE,
            ));
        }
    }
    for (dy, line) in [
        (278., tr("키보드부터 스위치, 키캡과 아티산까지.")),
        (305., tr("소장품과 조립 정보를 한곳에 기록해 보세요.")),
    ] {
        p.text(
            left(dy),
            Align2::LEFT_CENTER,
            line,
            FontId::proportional(18. * s),
            Color32::from_rgb(82, 73, 108),
        );
    }
    let mut action = None;
    let add = area(x, y + 355. * s, 164. * s, 54. * s);
    let resp = hit(ui, add, "add");
    p.rect_filled(
        add,
        12,
        if resp.hovered() {
            Color32::from_rgb(80, 44, 193)
        } else {
            VIOLET
        },
    );
    p.text(
        add.center() + vec2(11. * s, 0.),
        Align2::CENTER_CENTER,
        tr("소장품 등록"),
        bold(17. * s),
        WHITE,
    );
    let c = add.center() - vec2(50. * s, 0.);
    for d in [vec2(7., 0.), vec2(0., 7.)] {
        p.line_segment([c - d * s, c + d * s], Stroke::new(2., WHITE));
    }
    if resp.clicked() {
        action = Some(Action::Add);
    }
    let view = add.translate(vec2(178. * s, 0.));
    let resp = hit(ui, view, "view");
    p.rect_filled(
        view,
        12,
        Color32::from_white_alpha(if resp.hovered() { 245 } else { 175 }),
    );
    p.text(
        view.center() - vec2(11. * s, 0.),
        Align2::CENTER_CENTER,
        tr("컬렉션 보기"),
        bold(15. * s),
        INK,
    );
    arrow(&p, view.center() + vec2(51. * s, 0.), INK, false);
    if resp.clicked() {
        action = Some(Action::Go(Page::List(None)));
    }
    let (section, _) = ui.allocate_exact_size(vec2(w, 254. * s), Sense::hover());
    let y = section.top() + 42. * s;
    p.text(
        pos2(x, y),
        Align2::LEFT_CENTER,
        tr("카테고리별 보기"),
        bold(24. * s),
        INK,
    );
    p.text(
        pos2(x + inner, y),
        Align2::RIGHT_CENTER,
        tr("전체 {n}개 품목").replace("{n}", &items.len().to_string()),
        FontId::proportional(15. * s),
        MUTED,
    );
    let gap = 16. * s;
    let cw = (inner - 4. * gap) / 5.;
    for (i, cat) in Category::ALL.into_iter().enumerate() {
        let rect = area(x + i as f32 * (cw + gap), y + 32. * s, cw, 143. * s);
        let resp = hit(ui, rect, cat.label());
        let hover = resp.hovered();
        p.rect(
            rect,
            18,
            WHITE,
            Stroke::new(
                if hover { 2. } else { 1. },
                if hover { VIOLET } else { LINE },
            ),
            StrokeKind::Inside,
        );
        let top = rect.left_top() + vec2(18., 26.) * s;
        p.text(
            top,
            Align2::LEFT_CENTER,
            tr(cat.label()),
            bold(18. * s),
            INK,
        );
        arrow(
            &p,
            pos2(rect.right() - 23. * s, top.y),
            if hover { VIOLET } else { MUTED },
            true,
        );
        let count = items.iter().filter(|item| item.category == cat).count();
        p.text(
            top + vec2(0., 29. * s),
            Align2::LEFT_CENTER,
            i18n::count(count),
            FontId::proportional(14. * s),
            MUTED,
        );
        art.icon(
            &p,
            cat,
            rect.right_bottom() - vec2(cw * 0.32, 53. * s),
            cw * 0.51,
        );
        if resp.clicked() {
            action = Some(Action::Go(Page::List(Some(cat))));
        }
    }
    action
}
