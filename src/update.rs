//! 시작 시 메타데이터만 확인하고 다운로드는 사용자가 선택한 뒤에 시작한다.
mod package;
use crate::i18n::tr;
use eframe::egui::{self, Context, Ui};
pub use package::Staged;
use std::sync::mpsc;

enum Event {
    Checked(Option<package::Update>),
    Ready(Staged),
}

#[derive(Default)]
pub struct Updater {
    pending: Option<mpsc::Receiver<Result<Event, &'static str>>>,
    available: Option<package::Update>,
    status: &'static str,
    installing: bool,
    notify: bool,
}

impl Updater {
    fn background(
        &mut self,
        ctx: &Context,
        task: impl FnOnce() -> Result<Event, &'static str> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.status = "";
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(task());
            ctx.request_repaint();
        });
    }

    pub fn check(&mut self, ctx: &Context) {
        if self.pending.is_none() {
            self.background(ctx, || package::check().map(Event::Checked));
        }
    }

    fn offer(&mut self, ui: &mut Ui) {
        let Some(update) = self.available.as_ref() else {
            return;
        };
        ui.strong(tr("Keyfolio {version} 업데이트가 있습니다.").replace("{version}", &update.tag));
        ui.label(tr(
            "업데이트를 누르면 설치 후 앱이 다시 시작됩니다. 소장품과 설정은 유지됩니다.",
        ));
        if !self.status.is_empty() {
            ui.colored_label(egui::Color32::DARK_RED, tr(self.status));
        }
        let update = update.clone();
        ui.horizontal_wrapped(|ui| {
            if ui.add(crate::editor::primary(tr("업데이트"))).clicked() {
                self.installing = true;
                self.background(ui.ctx(), move || package::prepare(update).map(Event::Ready));
            }
            if self.notify && ui.button(tr("나중에")).clicked() {
                self.notify = false;
            }
        });
    }

    pub fn settings(&mut self, ui: &mut Ui, automatic: &mut bool) {
        ui.heading(tr("앱 업데이트"));
        ui.checkbox(automatic, tr("시작할 때 새 버전 확인"));
        if self.pending.is_some() {
            ui.spinner();
        } else if self.available.is_some() {
            self.offer(ui);
        } else {
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr("업데이트 확인")).clicked() {
                    self.check(ui.ctx());
                }
                if !self.status.is_empty() {
                    ui.label(tr(self.status));
                }
            });
        }
    }

    /// 다른 모달에서 입력 중인 내용을 재시작으로 잃지 않도록 대기한다.
    pub fn tick(&mut self, ctx: &Context, can_prompt: bool) -> Option<Staged> {
        if let Some(rx) = &self.pending {
            let result = match rx.try_recv() {
                Ok(value) => Some(value),
                Err(mpsc::TryRecvError::Disconnected) => Some(Err(package::CHECK)),
                Err(mpsc::TryRecvError::Empty) => None,
            };
            if let Some(result) = result {
                self.pending = None;
                self.installing = false;
                match result {
                    Ok(Event::Checked(update)) => {
                        self.notify = update.is_some();
                        self.available = update;
                        if self.available.is_none() {
                            self.status = "최신 버전입니다.";
                        }
                    }
                    Ok(Event::Ready(staged)) => return Some(staged),
                    Err(error) => self.status = error,
                }
            }
        }
        if self.installing || (self.notify && can_prompt) {
            let modal = egui::Modal::new(egui::Id::unique("update")).show(ctx, |ui| {
                ui.set_width(390.);
                if self.installing {
                    ui.spinner();
                    ui.label(tr("업데이트 파일을 내려받고 검증하고 있습니다."));
                } else {
                    self.offer(ui);
                }
            });
            if !self.installing && modal.should_close() {
                self.notify = false;
            }
        }
        None
    }
}
