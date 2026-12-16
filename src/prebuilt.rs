use crate::i18n::tr;
use eframe::egui::{DragValue, Ui};

#[derive(Default, Clone)]
pub struct Prebuilt {
    pub name: String,
    pub maker: String,
    pub count: i64,
}

impl Prebuilt {
    pub fn show(&mut self, ui: &mut Ui, items: &[crate::Item]) {
        let switches = items
            .iter()
            .filter(|it| it.category == crate::Category::Switch);
        ui.horizontal_wrapped(|ui| {
            crate::editor::previous(
                ui,
                &mut self.name,
                208.,
                tr("기본 스위치 이름 *"),
                switches.clone().map(|it| it.name.as_str()),
            );
            crate::editor::previous(
                ui,
                &mut self.maker,
                170.,
                tr("제조사"),
                switches.map(|it| it.maker.as_str()),
            );
            ui.label(tr("장착 수량 *"));
            crate::home::input(
                ui,
                DragValue::new(&mut self.count)
                    .range(1..=999_999)
                    .clamp_existing_to_range(false)
                    .suffix(tr("개")),
            );
        });
        if self.count > 0 {
            ui.weak(
                tr("새 스위치 묶음으로 등록합니다. 보유 {n}개 · 장착 {n}개 · 잔여 0개")
                    .replace("{n}", &self.count.to_string()),
            );
        } else {
            ui.weak(tr("완제 키보드에 포함된 스위치 개수를 입력해 주세요."));
        }
    }
}
