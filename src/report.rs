use crate::i18n::tr;
use eframe::egui::{self, OpenUrl, TextEdit, Ui};
use reqwest::{Url, blocking::Client, redirect::Policy};
use std::{
    io::Read,
    sync::{Arc, mpsc},
    time::Duration,
};

const LIMIT: usize = 3;
const IMAGE_ERROR: &str =
    "이미지를 확인해 주세요. PNG, JPG, WebP 파일은 장당 12MB까지 선택할 수 있습니다.";
const IMAGE_COUNT: &str = "이미지는 최대 3장까지 첨부할 수 있습니다.";
const IMAGE_SERVICE: &str =
    "이미지를 접수할 수 없습니다. 잠시 후 다시 시도하거나 GitHub에서 직접 첨부해 주세요.";
const PRIVACY: &str =
    "이미지도 공개됩니다. 개인 정보를 가려 주세요. 첨부 서버에는 90일간 보관됩니다.";
const ISSUES: &str = "https://github.com/Leuconoe/keyfolio/issues";
const CREATED: &str = "이슈 #{id}을 등록했습니다.";
const UNCERTAIN: &str =
    "등록 결과를 확인하지 못했습니다. 다시 보내기 전에 GitHub 이슈 목록을 확인해 주세요.";

#[derive(Clone, PartialEq)]
struct Draft {
    title: String,
    body: String,
    include_environment: bool,
    images: Vec<Arc<[u8]>>,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            title: String::new(),
            body: String::new(),
            include_environment: true,
            images: Vec::new(),
        }
    }
}

fn environment() -> String {
    let platform = match std::env::consts::OS {
        "macos" => "macOS",
        "windows" => "Windows",
        "linux" => "Linux",
        other => other,
    };
    format!(
        "Keyfolio v{} · Desktop · {} ({})",
        env!("CARGO_PKG_VERSION"),
        platform,
        std::env::consts::ARCH
    )
}

impl Draft {
    fn report_body(&self) -> String {
        let text = self.body.trim();
        if self.include_environment {
            format!("{text}\n\n---\n{}", environment())
        } else {
            text.to_owned()
        }
    }

    fn validate(&self) -> Result<(), &'static str> {
        if self.title.trim().is_empty() || self.body.trim().is_empty() {
            return Err("제목과 내용을 모두 작성해 주세요.");
        }
        // Worker의 JavaScript 문자열 길이와 같은 기준으로 검사한다.
        if self.title.trim().encode_utf16().count() > 100
            || self.title.contains(['\r', '\n'])
            || self.report_body().encode_utf16().count() > 3000
        {
            return Err("제목은 한 줄 100자, 내용은 3,000자까지 작성할 수 있습니다.");
        }
        let plain = self.markdown().to_ascii_lowercase();
        if [
            "github_pat_",
            "ghp_",
            "gho_",
            "ghu_",
            "ghs_",
            "ghr_",
            "private key-----",
            "bearer ",
        ]
        .iter()
        .any(|prefix| plain.contains(prefix))
        {
            return Err("인증 정보로 보이는 문자열이 있습니다. 삭제 후 다시 시도해 주세요.");
        }
        Ok(())
    }

    fn submission(
        &self,
        client: &Client,
        mut url: Url,
    ) -> Result<reqwest::blocking::RequestBuilder, &'static str> {
        use reqwest::blocking::multipart::{Form, Part};
        self.validate()?;
        let title = self.title.trim();
        let body = self.report_body();
        let payload = serde_json::json!({"title":title,"body":body}).to_string();
        if payload.len() > 16384 {
            return Err("신고서가 너무 큽니다. 내용을 줄여 주세요.");
        }
        if self.images.is_empty() {
            url.set_path("/report");
            return Ok(client
                .post(url)
                .header("Content-Type", "application/json")
                .body(payload));
        }
        url.set_path("/report/images");
        let mut form = Form::new()
            .text("title", title.to_owned())
            .text("body", body);
        for image in &self.images {
            let file = Part::bytes(image.to_vec())
                .file_name("screen.png")
                .mime_str("image/png")
                .map_err(|_| IMAGE_ERROR)?;
            form = form.part("image", file);
        }
        Ok(client.post(url).multipart(form))
    }

    fn markdown(&self) -> String {
        format!("# {}\n\n{}", self.title.trim(), self.report_body())
    }

    fn github_url(&self) -> Url {
        let mut url = Url::parse(&format!("{ISSUES}/new")).unwrap();
        url.query_pairs_mut()
            .append_pair("title", self.title.trim())
            .append_pair("body", &self.report_body());
        url
    }
}

fn report_endpoint() -> &'static str {
    option_env!("KEYFOLIO_REPORT_URL")
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .unwrap_or("https://keyfolio-reports.n-leuconoe.workers.dev")
}

fn worker(input: &str) -> Result<Url, &'static str> {
    let invalid =
        "이슈 접수 설정을 확인해야 합니다. GitHub에서 직접 작성하거나 신고서를 저장해 주세요.";
    let mut url = Url::parse(input.trim()).map_err(|_| invalid)?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !matches!(url.path(), "/" | "/report" | "/health")
        || !url.host_str().is_some_and(|h| {
            h.ends_with(".workers.dev") && h.split('.').count() >= 4 && !h.contains("..")
        })
    {
        return Err(invalid);
    }
    url.set_path("/");
    Ok(url)
}

enum Done {
    Healthy,
    Created(u64),
}
type Reply = Result<Done, &'static str>;

fn request(mut url: Url, draft: Option<Draft>) -> Reply {
    let with_images = draft.as_ref().is_some_and(|d| !d.images.is_empty());
    let client = Client::builder()
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(if with_images { 60 } else { 20 }))
        .build()
        .map_err(|_| "연결을 준비하지 못했습니다.")?;
    let post = draft.is_some();
    let failure = if post {
        UNCERTAIN
    } else {
        "이슈 접수 서비스에 연결하지 못했습니다. 잠시 후 다시 시도해 주세요."
    };
    let req = if let Some(data) = draft {
        data.submission(&client, url)?
    } else {
        url.set_path("/health");
        client.get(url)
    };
    let res = req.send().map_err(|_| failure)?;
    let status = res.status().as_u16();
    let mut body = Vec::new();
    res.take(4096).read_to_end(&mut body).map_err(|_| failure)?;
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
    match (post, status) {
        (false, 200) if json["configured"] == true => Ok(Done::Healthy),
        (true, 201) => json["number"]
            .as_u64()
            .filter(|n| *n > 0)
            .map(Done::Created)
            .ok_or(failure),
        (_, 429) => Err("접수 요청이 많습니다. 1분 후 다시 시도해 주세요."),
        (_, 400 | 404 | 413 | 415 | 503) if with_images => Err(IMAGE_SERVICE),
        (_, 503) => Err(
            "이슈 접수 설정을 확인해야 합니다. GitHub에서 직접 작성하거나 신고서를 저장해 주세요.",
        ),
        (_, 422) => {
            Err("GitHub가 신고서를 받지 않았습니다. 중복 신고 여부와 내용을 확인해 주세요.")
        }
        (_, 400 | 413) => Err("제목과 본문의 길이, 인증 정보 포함 여부를 확인해 주세요."),
        _ => Err(failure),
    }
}

#[derive(Default)]
pub struct Report {
    draft: Draft,
    thumbnails: Vec<egui::TextureHandle>,
    preview: Option<(Url, Draft)>,
    agreed: bool,
    pending: Option<mpsc::Receiver<Reply>>,
    sent: Option<(Draft, u64)>,
    message: String,
}

fn screenshot(ui: &mut Ui, tex: &egui::TextureHandle, width: f32) {
    ui.add(egui::Image::new(tex).max_size(egui::vec2(width, width * 0.7)))
        .on_hover_ui(|ui| {
            ui.add(egui::Image::new(tex).max_size(egui::vec2(560., 420.)));
        });
}

impl Report {
    fn start(&mut self, ctx: &egui::Context, url: Url, draft: Option<Draft>) {
        if self.pending.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.message.clear();
        self.preview = None;
        self.agreed = false;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(request(url, draft));
            ctx.request_repaint();
        });
    }

    fn poll(&mut self) {
        let Some(rx) = &self.pending else { return };
        self.message = match rx.try_recv() {
            Ok(Ok(Done::Healthy)) => {
                "이슈 접수 서비스에 연결했습니다. 이슈는 생성하지 않았습니다.".into()
            }
            Ok(Ok(Done::Created(number))) => {
                self.draft.images.clear();
                self.thumbnails.clear();
                self.sent = Some((self.draft.clone(), number));
                CREATED.into()
            }
            Ok(Err(e)) => e.into(),
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => UNCERTAIN.into(),
        };
        self.pending = None;
    }

    fn changed(&mut self) {
        self.preview = None;
        self.agreed = false;
        self.message.clear();
    }

    fn attach(&mut self, ctx: &egui::Context, result: Result<Vec<u8>, String>) {
        self.changed();
        if self.draft.images.len() >= LIMIT {
            self.message = IMAGE_COUNT.into();
            return;
        }
        let Ok(mut bytes) = result else {
            self.message = IMAGE_ERROR.into();
            return;
        };
        // 사진처럼 압축률이 낮은 화면도 PNG 용량 제한에 맞춘다.
        if bytes.len() > 2 * 1024 * 1024 {
            let Ok(resized) = image::load_from_memory(&bytes)
                .map_err(|e| e.to_string())
                .and_then(|img| crate::photo::encode(img.thumbnail(680, 680)))
            else {
                self.message = IMAGE_ERROR.into();
                return;
            };
            bytes = resized;
        }
        if let Ok(tex) = crate::home::texture(ctx, "report-image", &bytes) {
            self.thumbnails.push(tex);
            self.draft.images.push(bytes.into());
        } else {
            self.message = IMAGE_ERROR.into();
        }
    }

    fn attachments(&mut self, ui: &mut Ui) {
        if self.pending.is_none()
            && let Some(img) = ui.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::PasteImage(img) => Some(img.clone()),
                    _ => None,
                })
            })
        {
            self.attach(ui.ctx(), crate::photo::pasted(&img));
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(format!(
                "{} {}/{}",
                tr("이미지 첨부"),
                self.thumbnails.len(),
                LIMIT
            ));
            ui.add_enabled_ui(self.thumbnails.len() < LIMIT, |ui| {
                if ui.button(tr("+ 사진 추가")).clicked()
                    && let Some(paths) = rfd::FileDialog::new()
                        .add_filter(tr("이미지"), &["png", "jpg", "jpeg", "webp"])
                        .pick_files()
                {
                    if paths.len() + self.thumbnails.len() > LIMIT {
                        self.message = IMAGE_COUNT.into();
                    } else {
                        for path in paths {
                            self.attach(ui.ctx(), crate::photo::report_file(&path));
                            if !self.message.is_empty() {
                                break;
                            }
                        }
                    }
                }
                if ui.button(tr("사진 붙여넣기  Ctrl+V")).clicked() {
                    match crate::photo::clipboard() {
                        Ok(data) => self.attach(ui.ctx(), Ok(data)),
                        Err(e) => self.message = e,
                    }
                }
            });
        });
        if self.thumbnails.is_empty() {
            return;
        }
        let mut remove = None;
        ui.horizontal_wrapped(|ui| {
            for (i, tex) in self.thumbnails.iter().enumerate() {
                ui.vertical(|ui| {
                    ui.set_width(112.);
                    screenshot(ui, tex, 112.);
                    if ui.small_button(tr("사진 제거")).clicked() {
                        remove = Some(i);
                    }
                });
            }
        });
        if let Some(i) = remove {
            self.draft.images.remove(i);
            drop(self.thumbnails.remove(i));
            self.changed();
        }
        ui.label(tr(PRIVACY));
        ui.weak(tr("이미지는 비회원 신고에만 포함됩니다. GitHub에서 직접 작성할 때는 웹사이트에서 첨부해 주세요."));
    }

    pub fn show(&mut self, ui: &mut Ui) {
        self.poll();
        ui.label(tr(
            "GitHub에 등록한 이슈는 누구나 읽을 수 있습니다. 개인 정보와 인증 정보는 빼 주세요.",
        ));
        ui.add_enabled_ui(self.pending.is_none(),|ui|{
            ui.label(tr("제목"));
            let title=crate::home::input(ui,TextEdit::singleline(&mut self.draft.title).desired_width(f32::INFINITY).hint_text(tr("어떤 문제가 발생했나요?")));
            ui.label(tr("내용"));
            let body=crate::home::input(ui,TextEdit::multiline(&mut self.draft.body).desired_rows(5).desired_width(f32::INFINITY)
                .hint_text(tr("재현 순서, 기대한 결과, 실제 결과를 적어 주세요.")));
            let include=ui.checkbox(&mut self.draft.include_environment,tr("기본 환경 정보 포함"));
            if self.draft.include_environment {ui.weak(environment());}
            if title.changed()||body.changed()||include.changed(){self.changed();}
            self.attachments(ui);
            ui.horizontal_wrapped(|ui|{
                if ui.add_enabled(self.thumbnails.is_empty(),egui::Button::new(tr("GitHub에서 작성"))).on_hover_text(tr("브라우저에서 로그인 후 직접 제출합니다. 입력한 내용은 주소 기록에 남을 수 있습니다.")).clicked(){
                    if let Err(e)=self.draft.validate(){self.message=e.into();}
                    else{
                        let url=self.draft.github_url();
                        if url.as_str().len()>7500{
                            ui.ctx().copy_text(self.draft.markdown());
                            ui.ctx().open_url(OpenUrl::new_tab(format!("{ISSUES}/new")));
                            self.message="내용이 길어 복사했습니다. 브라우저에서 붙여 넣어 주세요.".into();
                        }else{ui.ctx().open_url(OpenUrl::new_tab(url.as_str()));}
                    }
                }
                if ui.button(tr("내용 복사")).clicked(){
                    ui.ctx().copy_text(self.draft.markdown());
                    self.message="신고서를 복사했습니다.".into();
                }
                if ui.button(tr("파일 저장")).clicked() && let Some(path)=rfd::FileDialog::new().set_file_name("Keyfolio-report.md").add_filter("Markdown",&["md"]).save_file(){
                    self.message=std::fs::write(path,self.draft.markdown()).map_or_else(|e|e.to_string(),|_|"신고서를 저장했습니다.".into());
                }
            });
            ui.separator();
            ui.horizontal_wrapped(|ui|{
                ui.label(tr("GitHub 계정 없이 신고하기"));
                if ui.button(tr("연결 확인")).clicked(){
                    match worker(report_endpoint()){
                        Ok(url)=>self.start(ui.ctx(),url,None),
                        Err(e)=>self.message=e.into(),
                    }
                }
            });
            let duplicate=self.sent.as_ref().is_some_and(|(draft,_)|*draft==self.draft);
            if duplicate {ui.label(tr("이미 접수된 신고입니다."));}
            else if let Some((url,draft))=&self.preview{
                if draft!=&self.draft{
                    self.preview=None;self.agreed=false;
                    return;
                }
                ui.group(|ui|{
                    ui.strong(&draft.title);
                    ui.add(egui::Label::new(draft.report_body()).wrap());
                    if !self.thumbnails.is_empty(){
                        ui.horizontal_wrapped(|ui|{for tex in &self.thumbnails{screenshot(ui,tex,148.);}});
                        ui.label(tr(PRIVACY));
                    }
                });
                ui.checkbox(&mut self.agreed,tr("공개 이슈로 등록하는 데 동의합니다"));
                let mut send=false;
                let mut cancel=false;
                ui.horizontal_wrapped(|ui|{
                    send=ui.add_enabled(self.agreed,egui::Button::new(tr("공개 이슈 등록"))).clicked();
                    cancel=ui.button(tr("취소")).clicked();
                });
                if send{self.start(ui.ctx(),url.clone(),Some(draft.clone()));}
                if cancel{self.preview=None;self.agreed=false;}
            }else if ui.add_enabled(self.pending.is_none(),egui::Button::new(tr("비회원 신고 미리보기"))).clicked(){
                match self.draft.validate().and_then(|_|worker(report_endpoint())){
                    Ok(url)=>{self.preview=Some((url,self.draft.clone()));self.agreed=false;self.message.clear();}
                    Err(e)=>self.message=e.into()
                }
            }
        });
        if self.pending.is_some() {
            ui.spinner();
        }
        if self.message == CREATED
            && let Some((_, id)) = &self.sent
        {
            ui.label(tr(CREATED).replace("{id}", &id.to_string()));
        } else if !self.message.is_empty() {
            ui.label(tr(&self.message));
        }
        if let Some((_, id)) = &self.sent
            && ui
                .link(tr("등록한 이슈 #{id} 열기").replace("{id}", &id.to_string()))
                .clicked()
        {
            ui.ctx()
                .open_url(OpenUrl::new_tab(format!("{ISSUES}/{id}")));
        }
        if ui.link(tr("GitHub 이슈 목록")).clicked() {
            ui.ctx().open_url(OpenUrl::new_tab(ISSUES));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_ui_hides_service_and_repository_in_all_languages() {
        use crate::i18n::Language;
        let ctx = egui::Context::default();
        crate::home::theme(&ctx);
        let mut report = Report {
            draft: Draft {
                title: "Test title".into(),
                body: "Test body".into(),
                ..Draft::default()
            },
            ..Default::default()
        };
        for (lang, _) in Language::ALL {
            lang.activate();
            for preview in [false, true] {
                report.preview = preview.then(|| {
                    (
                        worker("https://reports.test.workers.dev").unwrap(),
                        report.draft.clone(),
                    )
                });
                let output = ctx.run_ui(egui::RawInput::default(), |ui| report.show(ui));
                let text = output
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Text(t) => Some(t.galley.text()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                output.drop_without_applying_deltas();
                assert!(text.contains(tr("연결 확인")));
                assert!(text.contains(tr(if preview {
                    "공개 이슈 등록"
                } else {
                    "비회원 신고 미리보기"
                })));
                for internal in ["workers.dev", "Worker", "Leuconoe", "https://"] {
                    assert!(!text.contains(internal), "{lang:?} {internal}");
                }
            }
        }
        Language::Korean.activate();
    }

    #[test]
    fn worker_hosts_only() {
        assert_eq!(
            worker("https://report.user.workers.dev/report")
                .unwrap()
                .as_str(),
            "https://report.user.workers.dev/"
        );
        for bad in [
            "http://report.user.workers.dev",
            "https://report.user.workers.dev.evil.example",
            "https://foo.workers.dev@unknown.example",
            "https://report.user.workers.dev:1234",
            "https://report.user.workers.dev/?key=x",
            "https://example.com",
        ] {
            assert!(worker(bad).is_err());
        }
    }
    #[test]
    fn draft_validation_and_url_encoding() {
        let mut draft = Draft {
            title: "사진 & 등록".into(),
            body: "본문\n# line &labels=admin".into(),
            ..Draft::default()
        };
        assert!(draft.validate().is_ok());
        let url = draft.github_url();
        assert_eq!(url.path(), "/Leuconoe/keyfolio/issues/new");
        assert_eq!(url.query_pairs().count(), 2);
        assert_eq!(url.query_pairs().last().unwrap().1, draft.report_body());
        assert!(draft.markdown().ends_with(&environment()));
        draft.include_environment = false;
        assert_eq!(
            draft.github_url().query_pairs().last().unwrap().1,
            draft.body
        );
        assert!(!draft.markdown().contains(&environment()));
        draft.body = "a".repeat(3000);
        assert!(draft.validate().is_ok());
        draft.include_environment = true;
        assert!(draft.validate().is_err());
        draft.body = "🔎".repeat(1501);
        assert!(draft.validate().is_err());
        draft.body = "Authorization: Bearer test".into();
        assert!(draft.validate().is_err());
    }
    #[test]
    fn attachments_require_new_consent_and_stay_out_of_text() {
        let ctx = egui::Context::default();
        let url = worker(report_endpoint()).unwrap();
        let client = Client::new();
        let mut report = Report::default();
        report.draft.title = "issue".into();
        report.draft.body = "description".into();
        let original = report.draft.clone();
        let req = original
            .submission(&client, url.clone())
            .unwrap()
            .build()
            .unwrap();
        assert_eq!(req.url().path(), "/report");
        report.preview = Some((url.clone(), original.clone()));
        report.agreed = true;
        let file = std::path::Path::new("assets/categories.png");
        let bytes = crate::photo::report_file(file).unwrap();
        assert_eq!(bytes[25], 6);
        for _ in 0..4 {
            report.attach(&ctx, Ok(bytes.clone()));
        }
        assert!(report.preview.is_none() && !report.agreed);
        assert_eq!(report.draft.images.len(), 3);
        assert_eq!(report.message, IMAGE_COUNT);
        assert_eq!(report.draft.markdown(), original.markdown());
        assert_eq!(report.draft.github_url(), original.github_url());
        let mut req = report
            .draft
            .submission(&client, url)
            .unwrap()
            .build()
            .unwrap();
        assert_eq!(req.url().path(), "/report/images");
        assert!(
            req.headers()["content-type"]
                .to_str()
                .unwrap()
                .starts_with("multipart/form-data;")
        );
        let body = req.body_mut().as_mut().unwrap().buffer().unwrap();
        assert_eq!(
            String::from_utf8_lossy(body)
                .matches("filename=\"screen.png\"")
                .count(),
            3
        );
        assert!(!String::from_utf8_lossy(body).contains("categories.png"));
        let (tx, rx) = mpsc::channel();
        report.pending = Some(rx);
        tx.send(Ok(Done::Created(1))).unwrap();
        report.poll();
        assert!(report.draft.images.is_empty() && report.thumbnails.is_empty());
    }
    #[test]
    fn success_keeps_duplicate_guard() {
        let (tx, rx) = mpsc::channel();
        let mut report = Report {
            pending: Some(rx),
            ..Report::default()
        };
        tx.send(Ok(Done::Created(22))).unwrap();
        report.poll();
        assert!(report.pending.is_none());
        assert!(
            report
                .sent
                .is_some_and(|(draft, id)| draft == report.draft && id == 22)
        );
    }
}
