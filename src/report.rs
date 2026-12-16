use crate::i18n::tr;
use eframe::egui::{self, OpenUrl, TextEdit, Ui};
use reqwest::{Url, blocking::Client, redirect::Policy};
use std::{io::Read, sync::mpsc, time::Duration};

const ISSUES: &str = "https://github.com/Leuconoe/keyfolio/issues";
const CREATED: &str = "이슈 #{id}을 등록했습니다.";
const UNCERTAIN: &str =
    "등록 결과를 확인하지 못했습니다. 다시 보내기 전에 GitHub 이슈 목록을 확인해 주세요.";

#[derive(Clone, Default, PartialEq)]
struct Draft {
    title: String,
    body: String,
}

impl Draft {
    fn validate(&self) -> Result<(), &'static str> {
        if self.title.trim().is_empty() || self.body.trim().is_empty() {
            return Err("제목과 내용을 모두 작성해 주세요.");
        }
        // Worker의 JavaScript 문자열 길이와 같은 기준으로 검사한다.
        if self.title.trim().encode_utf16().count() > 100
            || self.title.contains(['\r', '\n'])
            || self.body.trim().encode_utf16().count() > 3000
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

    fn markdown(&self) -> String {
        format!("# {}\n\n{}", self.title.trim(), self.body.trim())
    }

    fn github_url(&self) -> Url {
        let mut url = Url::parse(&format!("{ISSUES}/new")).unwrap();
        url.query_pairs_mut()
            .append_pair("title", self.title.trim())
            .append_pair("body", self.body.trim());
        url
    }
}

fn worker(input: &str) -> Result<Url, &'static str> {
    let invalid = "https://로 시작하는 Worker 기본 주소를 입력해 주세요. 예시 https://keyfolio-reports.example.workers.dev";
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
    let client = Client::builder()
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|_| "연결을 준비하지 못했습니다.")?;
    let post = draft.is_some();
    let failure = if post {
        UNCERTAIN
    } else {
        "Worker 연결에 실패했습니다. 주소와 배포 상태를 확인해 주세요."
    };
    let req = if let Some(data) = draft {
        data.validate()?;
        url.set_path("/report");
        let payload =
            serde_json::json!({"title":data.title.trim(),"body":data.body.trim()}).to_string();
        if payload.len() > 16384 {
            return Err("신고서가 너무 큽니다. 내용을 줄여 주세요.");
        }
        client
            .post(url)
            .header("Content-Type", "application/json")
            .body(payload)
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
    preview: Option<(Url, Draft)>,
    agreed: bool,
    pending: Option<mpsc::Receiver<Reply>>,
    sent: Option<(Draft, u64)>,
    message: String,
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
                "Worker에 연결했습니다. 실제 이슈는 생성하지 않았습니다.".into()
            }
            Ok(Ok(Done::Created(number))) => {
                self.sent = Some((self.draft.clone(), number));
                CREATED.into()
            }
            Ok(Err(e)) => e.into(),
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => UNCERTAIN.into(),
        };
        self.pending = None;
    }

    pub fn show(&mut self, ui: &mut Ui, worker_url: &mut String) {
        self.poll();
        ui.label(tr("Leuconoe/keyfolio에 등록된 이슈는 누구나 읽을 수 있습니다. 개인 정보와 인증 정보는 빼 주세요."));
        ui.add_enabled_ui(self.pending.is_none(),|ui|{
            ui.label(tr("제목"));
            let title=crate::home::input(ui,TextEdit::singleline(&mut self.draft.title).desired_width(f32::INFINITY).hint_text(tr("어떤 문제가 발생했나요?")));
            ui.label(tr("내용"));
            let body=crate::home::input(ui,TextEdit::multiline(&mut self.draft.body).desired_rows(5).desired_width(f32::INFINITY)
                .hint_text(tr("재현 순서, 기대한 결과, 실제 결과를 적어 주세요.")));
            if title.changed()||body.changed(){self.preview=None;self.agreed=false;self.message.clear();}
            ui.horizontal_wrapped(|ui|{
                if ui.button(tr("GitHub에서 작성")).on_hover_text(tr("브라우저에서 로그인 후 직접 제출합니다. 입력한 내용은 주소 기록에 남을 수 있습니다.")).clicked(){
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
            ui.label(tr("GitHub 계정 없이 신고하기"));
            ui.label(tr("운영자가 제공한 Worker 주소만 사용하세요. 입력한 제목과 본문만 해당 서버로 보냅니다."));
            ui.horizontal_wrapped(|ui|{
                ui.label(tr("Worker 주소"));
                if crate::home::input(ui,TextEdit::singleline(worker_url).desired_width(318.).hint_text("https://keyfolio-reports.example.workers.dev")).changed(){
                    self.preview=None;self.agreed=false;self.message.clear();
                }
                if ui.button(tr("연결 확인")).clicked(){
                    match worker(worker_url){
                        Ok(url)=>self.start(ui.ctx(),url,None),
                        Err(e)=>self.message=e.into(),
                    }
                }
            });
            let duplicate=self.sent.as_ref().is_some_and(|(draft,_)|*draft==self.draft);
            if duplicate {ui.label(tr("이미 접수된 신고입니다."));}
            else if let Some((url,draft))=&self.preview{
                if worker(worker_url).as_ref().ok()!=Some(url)||draft!=&self.draft{
                    self.preview=None;self.agreed=false;
                    return;
                }
                ui.group(|ui|{
                    ui.add(egui::Label::new(tr("전송 대상  {url}").replace("{url}",url.as_str())).wrap());
                    ui.strong(&draft.title);
                    ui.add(egui::Label::new(&draft.body).wrap());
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
                match self.draft.validate().and_then(|_|worker(worker_url)){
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
        if let Some((_, id)) = &self.sent {
            ui.hyperlink_to(
                tr("등록한 이슈 #{id} 열기").replace("{id}", &id.to_string()),
                format!("{ISSUES}/{id}"),
            );
        }
        ui.hyperlink_to(tr("GitHub 이슈 목록"), ISSUES);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        };
        assert!(draft.validate().is_ok());
        let url = draft.github_url();
        assert_eq!(url.path(), "/Leuconoe/keyfolio/issues/new");
        assert_eq!(url.query_pairs().count(), 2);
        assert_eq!(url.query_pairs().last().unwrap().1, draft.body);
        draft.body = "🔎".repeat(1501);
        assert!(draft.validate().is_err());
        draft.body = "Authorization: Bearer test".into();
        assert!(draft.validate().is_err());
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
