//! 동기화 폴더에서는 완성된 세대별 파일만 교환한다. 시각 대신 직전 세대 ID로 분기를 감지한다.
use crate::{drive, store::Store};
use rusqlite::{Connection, OptionalExtension, types::ValueRef};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

const ROOT: &str = "000000000000000000000000";
const FORK: &str = "다른 기기의 변경과 충돌했습니다. 양쪽을 보관했습니다. 수동 백업 후 사용할 사본을 정하고 새 동기화 폴더를 선택하세요.";
const INCOMPLETE: &str =
    "동기화 파일이 누락되거나 변경되었습니다. Drive 동기화 완료 후 다시 확인하세요.";

#[derive(PartialEq, Eq, Debug)]
struct Head {
    id: String,
    digest: String,
    path: PathBuf,
}

// 기기별 설정과 물리적 SQLite 페이지 순서는 제외하고 실제 데이터만 비교한다.
fn digest(db: &Connection) -> drive::Result<String> {
    let mut hash = blake3::Hasher::new();
    for query in [
        "SELECT key,value FROM collection_meta ORDER BY key",
        "SELECT id,info,photo FROM items ORDER BY id",
        "SELECT board,photo FROM gallery ORDER BY board,rowid",
        "SELECT category,name FROM subgroups ORDER BY category,name",
        "SELECT board,caps FROM keycap_links ORDER BY board",
        "SELECT board,switches,qty FROM mounts ORDER BY board,switches",
        "SELECT id,board,saved_at,summary FROM build_history ORDER BY id",
        "SELECT seq FROM sqlite_sequence WHERE name='items'",
    ] {
        hash.update(query.as_bytes());
        let mut stmt = db.prepare(query)?;
        let n = stmt.column_count();
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            for i in 0..n {
                match row.get_ref(i)? {
                    ValueRef::Null => {
                        hash.update(b"N");
                    }
                    ValueRef::Integer(v) => {
                        hash.update(b"I").update(&v.to_le_bytes());
                    }
                    ValueRef::Text(bytes) | ValueRef::Blob(bytes) => {
                        hash.update(b"B")
                            .update(&(bytes.len() as u64).to_le_bytes())
                            .update(bytes);
                    }
                    ValueRef::Real(_) => return Err("지원하지 않는 숫자 형식입니다.".into()),
                }
            }
        }
    }
    Ok(hash.finalize().to_hex()[..32].to_owned())
}

fn latest(folder: &Path, base: Option<&str>) -> drive::Result<Option<Head>> {
    let mut chain = BTreeMap::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(stem) = name
            .to_str()
            .and_then(|s| s.strip_prefix("Keyfolio-auto-"))
            .and_then(|s| s.strip_suffix(".sqlite3"))
        else {
            continue;
        };
        let mut parts = stem.splitn(4, '-');
        let (Some(parent), Some(id), Some(digest), Some(_)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(INCOMPLETE.into());
        };
        if !entry.file_type()?.is_file()
            || parent.len() != 24
            || id.len() != 24
            || digest.len() != 32
            || id == ROOT
            || ![parent, id, digest]
                .into_iter()
                .all(|s| s.bytes().all(|c| c.is_ascii_hexdigit()))
        {
            return Err(INCOMPLETE.into());
        }
        let head = Head {
            id: id.to_owned(),
            digest: digest.to_owned(),
            path: entry.path(),
        };
        if chain.insert(parent.to_owned(), head).is_some() {
            return Err(FORK.into());
        }
    }
    let mut last = None;
    let mut seen = base.is_none();
    while let Some(next) = chain.remove(last.as_ref().map_or(ROOT, |v: &Head| v.id.as_str())) {
        seen |= base == Some(next.id.as_str());
        last = Some(next);
    }
    if !seen || !chain.is_empty() {
        return Err(INCOMPLETE.into());
    }
    Ok(last)
}

fn remember(db: &Connection, key: &str, id: &str, hash: &str) -> drive::Result<()> {
    db.execute(
        "INSERT OR REPLACE INTO preferences(key,value) VALUES (?,?)",
        (key, format!("{id}:{hash}")),
    )?;
    Ok(())
}

fn run(store: &mut Store, folder: &Path) -> drive::Result<String> {
    if !folder.is_dir() {
        return Err("Drive 동기화 폴더를 먼저 선택하거나 연결 상태를 확인해 주세요.".into());
    }
    let folder = folder.canonicalize()?;
    let key = format!(
        "autosync:{}",
        blake3::hash(folder.to_string_lossy().as_bytes())
    );
    let checkpoint = store
        .0
        .query_row("SELECT value FROM preferences WHERE key=?", [&key], |r| {
            r.get::<_, String>(0)
        })
        .optional()?;
    let base = checkpoint
        .as_deref()
        .map(|s| s.split_once(':').ok_or(INCOMPLETE))
        .transpose()?;
    let last = base.map(|p| p.0);
    let remote = latest(&folder, last)?;
    let hash = digest(&store.0)?;
    let empty = !store.0.prepare("SELECT 1 FROM items LIMIT 1")?.exists([])?;
    if let Some(head) = remote.as_ref() {
        let candidate = drive::inspect(store, &head.path)?;
        if digest(&candidate.staged.0)? != head.digest {
            return Err(INCOMPLETE.into());
        }
        if head.digest == hash {
            if last != Some(&head.id) {
                remember(&store.0, &key, &head.id, &hash)?;
            }
            return Ok("최신 상태입니다.".into());
        }
        if last != Some(&head.id) {
            let clean = base.map_or(
                empty
                    && !store
                        .0
                        .prepare("SELECT 1 FROM subgroups LIMIT 1")?
                        .exists([])?,
                |(_, before)| before == hash,
            );
            if !clean {
                return Err(FORK.into());
            }
            if !candidate
                .staged
                .0
                .prepare("SELECT 1 FROM items LIMIT 1")?
                .exists([])?
            {
                return Err("빈 백업으로 자동 교체할 수 없습니다.".into());
            }
            // 복원할 사본에 현재 기기의 경로와 설정을 넣어 데이터와 함께 원자적으로 복원한다.
            candidate.staged.0.execute("DELETE FROM preferences", [])?;
            {
                let mut stmt = store.0.prepare("SELECT key,value FROM preferences")?;
                let mut rows = stmt.query([])?;
                while let Some(r) = rows.next()? {
                    candidate.staged.0.execute(
                        "INSERT INTO preferences VALUES (?,?)",
                        (r.get::<_, String>(0)?, r.get::<_, String>(1)?),
                    )?;
                }
            }
            remember(&candidate.staged.0, &key, &head.id, &head.digest)?;
            if latest(&folder, last)? != remote || digest(&store.0)? != hash {
                return Err(FORK.into());
            }
            drive::restore(store, &candidate)?;
            return Ok("이전 데이터를 로컬 백업하고 다른 기기의 변경을 적용했습니다.".into());
        }
    }
    if empty {
        return if remote.is_some() {
            Err("모든 항목이 삭제되어 자동 업로드를 중단했습니다. 원격 사본을 유지합니다.".into())
        } else {
            Ok("첫 소장품을 등록하면 동기화합니다.".into())
        };
    }
    let id: String = store
        .0
        .query_row("SELECT lower(hex(randomblob(12)))", [], |r| r.get(0))?;
    if latest(&folder, last)? != remote || digest(&store.0)? != hash {
        return Err(FORK.into());
    }
    let file = drive::snapshot(
        store,
        &folder,
        &format!("auto-{}-{id}-{hash}", last.unwrap_or(ROOT)),
    )?;
    if latest(&folder, last)?.is_none_or(|h| h.path != file) {
        return Err(FORK.into());
    }
    remember(&store.0, &key, &id, &hash)?;
    Ok("동기화 폴더에 새 사본을 저장했습니다. Drive 업로드 완료를 확인하세요.".into())
}

// 종료 오류가 다음 실행까지 보존되므로 상태 원문은 그대로 전달하고 표시 시점에 tr을 적용한다.
pub fn sync(store: &mut Store, folder: &str) -> Result<String, String> {
    run(store, Path::new(folder)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Category, Item};
    #[test]
    fn conflict_status_uses_current_ui_language() {
        use crate::i18n::{Language, tr};
        for (lang, _) in Language::ALL {
            lang.activate();
            for original in [FORK, INCOMPLETE] {
                assert_eq!(tr(original) == original, lang == Language::Korean);
            }
        }
        Language::Korean.activate();
    }

    #[test]
    fn two_devices_preserve_prefs_and_detect_forks() -> drive::Result<()> {
        let nonce: String = Connection::open_in_memory()?.query_row(
            "SELECT lower(hex(randomblob(12)))",
            [],
            |r| r.get(0),
        )?;
        let dir = std::env::temp_dir().join(format!("Keyfolio-sync-test-{nonce}"));
        fs::create_dir(&dir)?;
        let folder = dir.join("sync");
        fs::create_dir(&folder)?;
        let mut a = Store::init(Connection::open(dir.join("a.db"))?)?;
        let mut b = Store::init(Connection::open(dir.join("b.db"))?)?;
        run(&mut a, &folder)?;
        assert!(latest(&folder, None)?.is_none());
        let mut item = Item::new(Category::Switch);
        item.name = "기본".into();
        let id = a.save(&item, Some(&[17, 18]))?;
        b.0.execute("INSERT INTO preferences VALUES ('ui','local')", [])?;
        run(&mut a, &folder)?;
        run(&mut b, &folder)?;
        assert_eq!(b.photo(id)?, Some(vec![17, 18]));
        assert!(
            b.0.prepare("SELECT 1 FROM preferences WHERE key='ui' AND value='local'")?
                .exists([])?
        );
        run(&mut b, &folder)?;
        assert_eq!(fs::read_dir(&folder)?.count(), 1);
        item.id = Some(id);
        item.name = "원격".into();
        a.save(&item, None)?;
        run(&mut a, &folder)?;
        item.name = "로컬".into();
        b.save(&item, None)?;
        assert!(run(&mut b, &folder).is_err());
        assert_eq!(b.load()?[0].name, "로컬");
        assert_eq!(a.load()?[0].name, "원격");
        a.delete(id)?;
        assert!(run(&mut a, &folder).is_err());
        assert_eq!(fs::read_dir(&folder)?.count(), 2);
        let bogus = folder.join(format!(
            "Keyfolio-auto-{ROOT}-{}-{}-test.sqlite3",
            "a".repeat(24),
            "b".repeat(32)
        ));
        fs::write(&bogus, [])?;
        assert_eq!(latest(&folder, None).unwrap_err().to_string(), FORK);
        drop(a);
        drop(b);
        for sub in [folder, dir.join("backups")] {
            for file in fs::read_dir(&sub)? {
                fs::remove_file(file?.path())?;
            }
            fs::remove_dir(sub)?;
        }
        for name in ["a.db", "b.db"] {
            fs::remove_file(dir.join(name))?;
        }
        fs::remove_dir(dir)?;
        Ok(())
    }
}
