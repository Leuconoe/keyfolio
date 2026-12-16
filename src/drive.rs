//! Drive 클라이언트가 동기화할 파일은 완성된 SQLite 스냅샷으로 한정한다.
use crate::{i18n::tr, store::Store};
use eframe::egui::{self, Ui};
use rusqlite::{
    Connection, MAIN_DB,
    backup::{Backup, NO_PROGRESS, StepResult},
};
use std::{
    error::Error,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};

pub(crate) type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Default)]
pub struct Drive {
    candidate: Option<Candidate>,
    status: Option<Status>,
}

// 오류와 파일 경로를 번역문과 분리해 언어 변경 직후에도 다시 그린다.
enum Status {
    Saved(PathBuf),
    Restored(PathBuf),
    Failed(&'static str, String),
}

impl Status {
    fn message(&self) -> String {
        match self {
            Self::Saved(path) => format!(
                "{}\n{}",
                tr("파일 저장 완료. 다른 기기에서 열기 전에 Drive 동기화 상태를 확인하세요."),
                path.display()
            ),
            Self::Restored(path) => format!(
                "{}\n{}",
                tr("복원 완료. 교체 전 데이터는 다음 파일에 보관했습니다."),
                path.display()
            ),
            Self::Failed(operation, detail) => format!("{} · {}", tr(operation), tr(detail)),
        }
    }
}

// 확인 대화상자가 열린 동안 원격 파일이 바뀌어도 검증한 사본만 복원한다.
pub(crate) struct Candidate {
    pub(crate) staged: Store,
    _temporary: Temporary,
    original: PathBuf,
    count: usize,
}

struct Temporary(PathBuf);
impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn suffix(db: &Connection) -> Result<String> {
    Ok(db.query_row(
        "SELECT strftime('%Y%m%d-%H%M%S','now','localtime') || '-' || lower(hex(randomblob(5)))",
        [],
        |r| r.get(0),
    )?)
}

fn local_dir(db: &Store) -> Result<PathBuf> {
    Ok(
        Path::new(db.0.path().ok_or("저장 위치를 찾을 수 없습니다.")?)
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .ok_or("저장 폴더를 찾을 수 없습니다.")?
            .to_owned(),
    )
}

fn stage(db: &Store) -> Result<Temporary> {
    let path = local_dir(db)?.join(format!("keyfolio-{}.tmp", suffix(&db.0)?));
    File::create_new(&path)?;
    Ok(Temporary(path))
}

fn copy_to(src: &Path, dst: &Path) -> Result<()> {
    let mut input = File::open(src)?;
    let mut output = File::options().write(true).truncate(true).open(dst)?;
    io::copy(&mut input, &mut output)?;
    output.sync_all()?;
    Ok(())
}

fn verify(db: &Connection) -> Result<()> {
    let status: String = db.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    if status != "ok" || db.prepare("PRAGMA foreign_key_check")?.exists([])? {
        return Err("백업 파일의 구조 또는 연결 정보가 손상되었습니다.".into());
    }
    Ok(())
}

pub(crate) fn snapshot(db: &Store, folder: &Path, prefix: &str) -> Result<PathBuf> {
    if !folder.is_dir() {
        return Err("동기화 폴더를 열 수 없습니다. Drive 연결을 확인해 주세요.".into());
    }
    let local = stage(db)?;
    db.0.backup(MAIN_DB, &local.0, NO_PROGRESS)?;
    {
        let staged = Connection::open(&local.0)?;
        if prefix.starts_with("auto-") {
            staged.execute_batch("PRAGMA secure_delete=ON; DELETE FROM preferences; VACUUM;")?;
        }
        verify(&staged)?;
    }
    let final_path = folder.join(format!("Keyfolio-{prefix}-{}.sqlite3", suffix(&db.0)?));
    let partial = final_path.with_extension("partial");
    File::create_new(&partial)?;
    let temp = Temporary(partial);
    copy_to(&local.0, &temp.0)?;
    fs::rename(&temp.0, &final_path)?;
    Ok(final_path)
}

pub(crate) fn inspect(db: &Store, path: &Path) -> Result<Candidate> {
    if fs::canonicalize(path)? == fs::canonicalize(db.0.path().ok_or("저장 경로 오류")?)? {
        return Err("사용 중인 DB 대신 백업 파일을 선택해 주세요.".into());
    }
    let local = stage(db)?;
    copy_to(path, &local.0)?;
    let conn = Connection::open(&local.0)?;
    conn.execute_batch("PRAGMA trusted_schema=OFF;")?;
    verify(&conn)?;
    // 다른 앱의 DB, 추가 트리거, 호환되지 않는 스키마는 수용하지 않는다.
    let schema = Store::init(Connection::open_in_memory()?)?;
    let mut tables = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT name,sql FROM sqlite_schema WHERE sql IS NOT NULL AND name NOT GLOB 'sqlite_*'",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let name: String = row.get(0)?;
            let sql: String = row.get(1)?;
            if !schema
                .0
                .prepare("SELECT 1 FROM sqlite_schema WHERE name=? AND sql=?")?
                .exists((&name, sql))?
            {
                return Err("지원하지 않는 백업 형식입니다. Keyfolio 버전을 확인해 주세요.".into());
            }
            tables.push(name);
        }
    }
    if !["items", "mounts", "subgroups"]
        .iter()
        .all(|name| tables.iter().any(|s| s == name))
    {
        return Err("Keyfolio 백업 파일을 선택해 주세요.".into());
    }
    let staged = Store::init(conn)?;
    let items = staged.load()?;
    for item in &items {
        item.validate()?;
    }
    staged.groups()?;
    Ok(Candidate {
        staged,
        _temporary: local,
        original: path.to_owned(),
        count: items.len(),
    })
}

pub(crate) fn restore(db: &mut Store, candidate: &Candidate) -> Result<PathBuf> {
    let folder = local_dir(db)?.join("backups");
    fs::create_dir_all(&folder)?;
    let safety = snapshot(db, &folder, "before-restore")?;
    // SQLite가 전체 교체를 한 트랜잭션으로 수행한다. 잠금 충돌 시 기존 DB를 유지한다.
    if Backup::new(&candidate.staged.0, &mut db.0)?.step(-1)? != StepResult::Done {
        return Err("다른 창에서 DB를 사용 중입니다. 해당 창을 닫고 다시 시도해 주세요.".into());
    }
    Ok(safety)
}

impl Drive {
    pub fn show(&mut self, ui: &mut Ui, db: &mut Store, folder: &mut String) -> bool {
        ui.label(tr("Google Drive 백업 및 복원"));
        ui.label(tr("PC에 연결된 내 드라이브 폴더를 선택하세요. 구매 정보·사진·설정·빌드 이력도 포함되므로 공유 폴더는 피하세요."));
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("폴더 선택")).clicked()
                && let Some(dir) = rfd::FileDialog::new().pick_folder()
            {
                *folder = dir.to_string_lossy().into_owned();
                self.status = None;
            }
            if ui
                .add_enabled(!folder.is_empty(), egui::Button::new(tr("백업 만들기")))
                .clicked()
            {
                self.status = Some(match snapshot(db, Path::new(folder), "backup") {
                    Ok(path) => Status::Saved(path),
                    Err(e) => Status::Failed("백업 실패", e.to_string()),
                });
            }
            if ui.button(tr("백업 파일 열기")).clicked() {
                let mut dialog = rfd::FileDialog::new().add_filter("Keyfolio", &["sqlite3"]);
                if !folder.is_empty() {
                    dialog = dialog.set_directory(&*folder);
                }
                if let Some(path) = dialog.pick_file() {
                    self.status = None;
                    self.candidate = match inspect(db, &path) {
                        Ok(c) => Some(c),
                        Err(e) => {
                            self.status = Some(Status::Failed("백업 확인 실패", e.to_string()));
                            None
                        }
                    };
                }
            }
        });
        if !folder.is_empty() {
            ui.label(tr("저장 폴더  {folder}").replace("{folder}", folder));
        }
        if let Some(c) = &self.candidate {
            ui.separator();
            ui.label(c.original.display().to_string());
            ui.label(
                tr("백업에 품목 {count}개가 있습니다.").replace("{count}", &c.count.to_string()),
            );
            ui.colored_label(egui::Color32::DARK_RED,tr("현재 DB를 먼저 로컬에 백업한 뒤 선택한 파일로 교체합니다. 두 데이터는 병합되지 않습니다."));
            if ui.button(tr("현재 DB 백업 후 복원")).clicked() {
                match restore(db, c) {
                    Ok(p) => {
                        self.status = Some(Status::Restored(p));
                        self.candidate = None;
                        return true;
                    }
                    Err(e) => self.status = Some(Status::Failed("복원 실패", e.to_string())),
                }
            }
            if ui.button(tr("복원 취소")).clicked() {
                self.candidate = None;
            }
        }
        if let Some(status) = &self.status {
            ui.label(status.message());
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Category, Item};

    #[test]
    fn translated_status_keeps_the_original_path() {
        use crate::i18n::Language;
        let path = PathBuf::from("내 드라이브/Keyfolio.sqlite3");
        let status = Status::Saved(path.clone());
        for (lang, _) in Language::ALL {
            lang.activate();
            let text = status.message();
            assert!(text.ends_with(&*path.to_string_lossy()));
            assert_eq!(text.starts_with("파일 저장 완료"), lang == Language::Korean);
        }
        Language::Korean.activate();
    }

    #[test]
    fn restore_snapshot_and_previous_state() -> Result<()> {
        let dir = std::env::temp_dir().join(suffix(&Connection::open_in_memory()?)?);
        fs::create_dir(&dir)?;
        let path = dir.join("live.sqlite3");
        let mut db = Store::init(Connection::open(&path)?)?;
        let mut board = Item::new(Category::Keyboard);
        board.name = "나의 키보드".into();
        board.gallery.push(vec![7, 8, 9]);
        let bid = db.save(&board, Some(&[1, 2, 3]))?;
        db.0.execute("INSERT INTO preferences VALUES ('test','ok')", [])?;
        let manual = snapshot(&db, &dir, "backup")?;
        let auto = snapshot(&db, &dir, "auto-test")?;
        assert!(
            !inspect(&db, &auto)?
                .staged
                .0
                .prepare("SELECT 1 FROM preferences")?
                .exists([])?
        );
        assert!(inspect(&db, &path).is_err());
        let bad = dir.join("bad.sqlite3");
        fs::write(&bad, b"not SQLite")?;
        assert!(inspect(&db, &bad).is_err());
        let candidate = inspect(&db, &manual)?;
        assert_eq!(candidate.count, 1);
        db.delete(bid)?;
        let before = restore(&mut db, &candidate)?;
        assert_eq!(inspect(&db, &before)?.count, 0);
        assert_eq!(db.load()?[0].name, board.name);
        assert_eq!(db.photo(bid)?, Some(vec![1, 2, 3]));
        assert_eq!(crate::gallery::load(&db, bid)?, board.gallery);
        assert_eq!(db.history(bid)?.len(), 1);
        assert!(
            db.0.prepare("SELECT 1 FROM preferences WHERE key='test' AND value='ok'")?
                .exists([])?
        );
        drop(candidate);
        drop(db);
        for file in [manual, auto, bad, before, path] {
            fs::remove_file(file)?;
        }
        fs::remove_dir(dir.join("backups"))?;
        fs::remove_dir(dir)?;
        Ok(())
    }
}
