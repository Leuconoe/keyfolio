use crate::{
    editor,
    home::{self, MUTED, VIOLET, bold},
    i18n::{Language, tr},
    settings::Preferences,
};
use eframe::egui::*;

pub fn profile(ui: &mut Ui, pref: &mut Preferences) {
    ui.horizontal_wrapped(|ui| {
        for (language, name) in Language::ALL {
            ui.selectable_value(&mut pref.language, language, name);
        }
    });
    ui.add_space(6.);
    ui.label(RichText::new(tr("기본 닉네임")).font(bold(16.)));
    if home::input(
        ui,
        TextEdit::singleline(&mut pref.signature.nickname)
            .desired_width(285.)
            .char_limit(36)
            .hint_text(tr("선택 사항")),
    )
    .changed()
    {
        pref.signature.enabled = false;
    }
    ui.colored_label(
        MUTED,
        tr("스냅샷에서 공개 닉네임을 선택할 때만 표시합니다."),
    );
}

pub struct Tutorial {
    step: usize,
    draft: Preferences,
    manual: bool,
}

impl Tutorial {
    pub fn new(pref: &Preferences) -> Self {
        Self {
            step: 0,
            draft: pref.clone(),
            manual: !editor::CURRENCIES.contains(&pref.currency.as_str()),
        }
    }

    fn finish(&self, saved: &mut Preferences, apply: bool) {
        if apply {
            saved.language = self.draft.language;
            saved.signature.clone_from(&self.draft.signature);
            saved.signature.nickname = saved.signature.nickname.trim().to_owned();
            saved.currency.clone_from(&self.draft.currency);
            saved.start_list = self.draft.start_list;
            saved.auto_photo = self.draft.auto_photo;
        }
        saved.tutorial_seen = true;
    }

    pub fn show(&mut self, ctx: &Context, saved: &mut Preferences) -> bool {
        self.draft.language.activate();
        let mut finish = None;
        Modal::new(Id::unique("setup-tutorial"))
            .frame(Frame::new().inner_margin(28).corner_radius(20).fill(Color32::WHITE))
            .show(ctx,|ui| {
                ui.set_width(602.);
                ui.spacing_mut().item_spacing.y=10.;
                ui.horizontal(|ui|{
                    ui.label(RichText::new("Keyfolio").font(bold(20.)).color(VIOLET));
                    ui.colored_label(MUTED,format!("{} / 3",self.step+1));
                    ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                        if ui.button(tr("건너뛰기")).clicked(){finish=Some(false);}
                    });
                });
                let (bar,_)=ui.allocate_exact_size(vec2(ui.available_width(),4.),Sense::hover());
                for n in 0..3 {
                    let part=(bar.width()+6.)/3.;
                    ui.painter().rect_filled(Rect::from_min_size(bar.min+vec2(n as f32*part,0.),vec2(part-6.,4.)),2,
                        if n<=self.step{VIOLET}else{home::LINE});
                }
                ui.add_space(4.);
                let mut valid=true;
                ui.vertical(|ui|{
                    ui.set_min_height(235.);
                    match self.step {
                        0=>{
                            ui.heading(tr("Keyfolio에 오신 것을 환영합니다"));
                            ui.label(tr("언어"));
                            profile(ui,&mut self.draft);
                        }
                        1=>{
                            ui.heading(tr("컬렉션 기본 설정"));
                            ui.label(tr("시작 화면"));
                            ui.horizontal(|ui|{
                                ui.selectable_value(&mut self.draft.start_list,false,tr("홈"));
                                ui.selectable_value(&mut self.draft.start_list,true,tr("내 컬렉션"));
                            });
                            ui.label(tr("새 소장품의 구매 통화를 선택하세요."));
                            editor::currencies(ui,&mut self.draft.currency,&mut self.manual);
                            valid=self.draft.currency.len()==3 && self.draft.currency.bytes().all(|ch|ch.is_ascii_uppercase());
                            if !valid {ui.colored_label(Color32::DARK_RED,tr("통화 코드 세 글자를 입력해 주세요."));}
                            ui.checkbox(&mut self.draft.auto_photo,tr("KeyLab DB 제품 사진 함께 가져오기"));
                        }
                        _=>{
                            ui.heading(tr("첫 소장품 등록하기"));
                            for (n,key) in [
                                "소장품 등록에서 카테고리를 고르고 이름과 수량을 입력하세요.",
                                "키보드에 스위치를 연결하면 장착 수량과 남은 수량을 볼 수 있습니다.",
                                "키보드 보기에서 공유용 스냅샷을 만들고 공개할 사양을 선택하세요.",
                            ].iter().enumerate() {
                                ui.horizontal(|ui|{
                                    ui.label(RichText::new(format!("0{}",n+1)).color(VIOLET).font(bold(16.)));
                                    ui.add(Label::new(tr(key)).wrap());
                                });
                            }
                            ui.colored_label(MUTED,tr("설정에서 언제든지 다시 볼 수 있습니다."));
                        }
                    }
                });
                ui.separator();
                ui.horizontal(|ui|{
                    if self.step>0 && ui.button(tr("이전")).clicked(){self.step-=1;}
                    ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                        let last=self.step==2;
                        if ui.add_enabled(valid,editor::primary(if last{tr("시작하기")}else{tr("다음")})).clicked(){
                            if last{finish=Some(true);}else{self.step+=1;}
                        }
                    });
                });
            });
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            finish = Some(false);
        }
        if let Some(apply) = finish {
            self.finish(saved, apply);
            saved.language.activate();
            ctx.request_repaint();
            return true;
        }
        false
    }
}

#[test]
fn tutorial_skips_or_applies_then_stays_closed() {
    let store = crate::Store::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
    let mut saved = Preferences::load(&store);
    assert!(!saved.tutorial_seen);
    let mut setup = Tutorial::new(&saved);
    setup.draft.signature.nickname = "  Mindy  ".into();
    setup.draft.language = Language::English;
    setup.draft.currency = "USD".into();
    setup.finish(&mut saved, false);
    assert_eq!(saved.language, Language::Korean);
    assert!(saved.signature.nickname.is_empty());
    saved.save(&store).unwrap();
    assert!(Preferences::load(&store).tutorial_seen);
    setup.finish(&mut saved, true);
    saved.save(&store).unwrap();
    let loaded = Preferences::load(&store);
    assert_eq!(loaded.signature.nickname, "Mindy");
    assert!(!loaded.signature.enabled);
    assert_eq!(loaded.language, Language::English);
    assert_eq!(loaded.currency, "USD");
    assert!(loaded.tutorial_seen);
}
