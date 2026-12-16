use crate::i18n::{Language, tr};
use crate::{Item, Store, drive, editor, gallery, report, transfer};
use eframe::egui::*;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct Preferences {
    pub language: Language,
    pub view: crate::views::View,
    pub currency: String,
    pub start_list: bool,
    pub hide_purchase_totals: bool,
    pub check_updates: bool,
    pub auto_photo: bool,
    pub snapshot: gallery::Options,
    pub signature: gallery::Signature,
    pub tutorial_seen: bool,
    pub folder: String,
    pub sync_enabled: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            language: Language::default(),
            view: crate::views::View::default(),
            currency: "KRW".into(),
            start_list: false,
            hide_purchase_totals: false,
            check_updates: true,
            auto_photo: true,
            snapshot: gallery::COMPACT,
            signature: Default::default(),
            tutorial_seen: false,
            sync_enabled: false,
            folder: String::new(),
        }
    }
}
impl Preferences {
    pub fn load(db: &Store) -> Self {
        db.0.query_row("SELECT value FROM preferences WHERE key='ui'", [], |r| {
            r.get::<_, String>(0)
        })
        .optional()
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
    }
    pub fn save(&self, db: &Store) -> Result<(), String> {
        let json = serde_json::to_string(self).map_err(|e| e.to_string())?;
        db.0.execute("INSERT OR REPLACE INTO preferences VALUES ('ui',?)", [json])
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

#[test]
fn legacy_report_endpoint_is_not_reused_or_saved() {
    let store = Store::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
    store
        .0
        .execute(
            "INSERT OR REPLACE INTO preferences VALUES ('ui',?)",
            [r#"{"currency":"USD","endpoint":"https://reports.custom.workers.dev"}"#],
        )
        .unwrap();
    let prefs = Preferences::load(&store);
    assert_eq!(prefs.currency, "USD");
    assert!(
        serde_json::to_value(prefs)
            .unwrap()
            .get("endpoint")
            .is_none()
    );
}

#[derive(Default)]
pub struct Settings {
    pub open: bool,
    pub updater: crate::update::Updater,
    tutorial: Option<crate::setup::Tutorial>,
    tab: usize,
    report: report::Report,
    transfer: transfer::Transfer,
    excel: crate::sheet_import::Import,
    snapshot_import: crate::snapshot_import::Import,
    drive: drive::Drive,
    manual: bool,
    code: String,
    pub status: String,
}
impl Settings {
    pub fn start_tutorial(&mut self, pref: &Preferences) {
        self.tutorial = Some(crate::setup::Tutorial::new(pref));
        self.open = true;
    }

    pub fn show(
        &mut self,
        ctx: &Context,
        pref: &mut Preferences,
        items: &[Item],
        store: &mut Store,
    ) -> bool {
        if let Some(tutorial) = &mut self.tutorial {
            if tutorial.show(ctx, pref) {
                self.tutorial = None;
                self.manual = false;
                self.open = false;
            }
            return false;
        }
        let mut restored = false;
        let modal=Modal::new(Id::unique("settings")).frame(Frame::new().inner_margin(24).corner_radius(18).fill(Color32::WHITE)).show(ctx,|ui|{
            ui.set_width(738.);
            // 바깥 여백은 위아래 16pt, 프레임 안쪽은 각각 24pt로 유지한다.
            let height = (ctx.content_rect().height() - 32.).min(800.);
            ui.set_max_height(height - 48.);
            ui.horizontal(|ui|{
                ui.heading(tr("설정"));
                ui.label(format!("Keyfolio v{}",env!("CARGO_PKG_VERSION")));
                ui.with_layout(Layout::right_to_left(Align::Center),|ui|{if ui.button(tr("닫기")).clicked(){self.open=false;}});
            });
            ui.horizontal_wrapped(|ui|{
                for (n,label) in ["기본 설정","XLSX · Notion","Google Drive","이슈 리포트","스냅샷 가져오기"].iter().enumerate(){
                    ui.selectable_value(&mut self.tab,n,tr(label));
                }
            });
            ui.separator();
            ScrollArea::vertical().id_salt(("tab",self.tab)).auto_shrink([true, false]).show(ui,|ui|{
                match self.tab{
                    0=>{
                        ui.horizontal(|ui|{
                            ui.heading(tr("언어"));
                            ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                                if ui.button(tr("설정 튜토리얼 다시 보기")).clicked(){self.start_tutorial(pref);}
                            });
                        });
                        crate::setup::profile(ui,pref);
                        ui.separator();
                        ui.heading(tr("시작 화면"));
                        ui.horizontal(|ui|{
                            ui.selectable_value(&mut pref.start_list,false,tr("홈"));
                            ui.selectable_value(&mut pref.start_list,true,tr("내 컬렉션"));
                        });
                        ui.separator();
                        ui.heading(tr("구매 내역"));
                        ui.checkbox(&mut pref.hide_purchase_totals,tr("총 금액 숨김"));
                        ui.separator();
                        ui.heading(tr("새 소장품"));
                        if !self.manual{self.code=pref.currency.clone();self.manual = !editor::CURRENCIES.contains(&self.code.as_str());}
                        editor::currencies(ui,&mut self.code,&mut self.manual);
                        if self.code.len()==3 && self.code.bytes().all(|c|c.is_ascii_uppercase()){pref.currency=self.code.clone();}
                        else{ui.label(tr("통화 코드 세 글자를 입력해 주세요."));}
                        ui.checkbox(&mut pref.auto_photo,tr("KeyLab DB 제품 사진 함께 가져오기"));
                        ui.label(tr("변경한 설정은 자동으로 저장됩니다."));
                        ui.separator();
                        self.updater.settings(ui,&mut pref.check_updates);
                    }
                    1=>{
                        restored=self.excel.show(ui,items,store);
                        ui.separator();
                        if !restored { self.transfer.show(ui,items,store); }
                    },
                    2=>{
                        let prior=pref.folder.clone();
                        restored=self.drive.show(ui,store,&mut pref.folder);
                        if restored{
                            let mut restored_pref=Preferences::load(store);
                            restored_pref.language=pref.language;
                            restored_pref.view=pref.view;
                            restored_pref.hide_purchase_totals=pref.hide_purchase_totals;
                            restored_pref.check_updates=pref.check_updates;
                            restored_pref.tutorial_seen=pref.tutorial_seen;
                            restored_pref.signature=pref.signature.clone();
                            restored_pref.folder=pref.folder.clone();
                            restored_pref.sync_enabled=false;
                            *pref=restored_pref;
                            self.status=match pref.save(store){Ok(())=>"복원 후 자동 동기화가 꺼졌습니다.".into(),Err(e)=>e};
                        }
                        if prior!=pref.folder{pref.sync_enabled=false;self.status.clear();}
                        ui.separator();
                        ui.label(tr("자동 동기화는 현재 기기와 선택한 폴더 사이에서 실행됩니다. 다른 기기의 변경과 충돌하면 자동 교체하지 않습니다."));
                        ui.add_enabled_ui(!pref.folder.is_empty(),|ui|{
                            ui.checkbox(&mut pref.sync_enabled,tr("앱 시작 및 종료 시 자동 동기화"));
                            if ui.button(tr("지금 동기화")).clicked(){
                                match crate::autosync::sync(store,&pref.folder){
                                    Ok(msg)=>{self.status=msg;restored=true;}
                                    Err(msg)=>self.status=msg,
                                }
                            }
                        });
                        ui.label(tr(&self.status));
                    }
                    4=>restored=self.snapshot_import.show(ui,items,store),
                    _=>self.report.show(ui),
                }
            });
        });
        if modal.should_close() {
            self.open = false;
        }
        if !self.open || self.tab != 1 {
            self.excel = Default::default();
        }
        if !self.open || self.tab != 4 {
            self.snapshot_import = Default::default();
        }
        restored
    }
}

#[test]
fn settings_tabs_keep_the_same_height_and_fit_the_window() {
    let ctx = Context::default();
    crate::home::theme(&ctx);
    let mut store = Store::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
    let mut pref = Preferences::default();
    let mut settings = Settings::default();
    for (width, height, expected) in [
        (1280., 800., 768.),
        (860., 600., 568.),
        (1920., 1080., 800.),
    ] {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(width, height));
        for tab in 0..5 {
            settings.tab = tab;
            // egui는 이전 프레임에서 측정한 크기로 모달을 중앙에 배치한다.
            for _ in 0..2 {
                let input = RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                };
                ctx.run_ui(input, |_| {
                    settings.show(&ctx, &mut pref, &[], &mut store);
                })
                .drop_without_applying_deltas();
            }
            let rect = ctx.memory(|m| m.area_rect(Id::unique("settings"))).unwrap();
            assert!(screen.contains_rect(rect), "tab {tab}: {rect:?}");
            assert!((rect.height() - expected).abs() < 1., "tab {tab}: {rect:?}");
        }
    }
}
