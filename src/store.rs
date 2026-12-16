use crate::model::{Category, Item};
use rusqlite::{Connection, params};
use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub struct Store(pub(crate) Connection);

impl Store {
    #[cfg(target_os = "macos")]
    pub fn open() -> Result<Self> {
        // .app 번들은 업데이트 시 교체되므로 사용자 데이터는 번들 밖에 둔다.
        let home = std::env::home_dir().ok_or("사용자 홈 폴더를 찾을 수 없습니다.")?;
        Self::open_in(&Self::mac_data_dir(&home)?)
    }

    #[cfg(any(target_os = "macos", test))]
    fn mac_data_dir(home: &std::path::Path) -> Result<std::path::PathBuf> {
        if !home.is_absolute() {
            return Err("사용자 홈 폴더의 절대 경로를 확인하세요.".into());
        }
        Ok(home.join("Library/Application Support/Keyfolio/data"))
    }

    #[cfg(not(target_os = "macos"))]
    pub fn open() -> Result<Self> {
        Self::open_beside(&std::env::current_exe()?)
    }

    #[cfg(any(not(target_os = "macos"), test))]
    fn open_beside(executable: &std::path::Path) -> Result<Self> {
        let dir = executable
            .parent()
            .ok_or("로컬 저장 경로를 찾을 수 없습니다.")?
            .join("data");
        Self::open_in(&dir)
    }

    fn open_in(dir: &std::path::Path) -> Result<Self> {
        let path = dir.join("collection.sqlite3");
        let open = || -> Result<Self> {
            std::fs::create_dir_all(dir)?;
            let db = Connection::open(&path)?;
            if db.is_readonly(rusqlite::MAIN_DB)? {
                return Err("데이터베이스가 읽기 전용입니다.".into());
            }
            Self::init(db)
        };
        open().map_err(|e| {
            let hint = if cfg!(target_os = "macos") {
                "Application Support 폴더의 쓰기 권한을 확인하세요."
            } else {
                "실행 파일과 data 폴더를 쓰기 가능한 위치에 두세요."
            };
            format!(
                "Keyfolio 데이터를 열 수 없습니다.\n{}\n{e}\n{hint}",
                path.display()
            )
            .into()
        })
    }

    pub(crate) fn init(db: Connection) -> Result<Self> {
        db.execute_batch(include_str!("schema.sql"))?;
        Ok(Self(db))
    }

    pub fn load(&self) -> Result<Vec<Item>> {
        let mut items = BTreeMap::new();
        let mut stmt = self.0.prepare("SELECT id, info FROM items")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let id: i64 = row.get(0)?;
            let mut item: Item = serde_json::from_str(&row.get::<_, String>(1)?)?;
            item.normalize_switch_pressures();
            item.id = Some(id);
            items.insert(id, item);
        }
        let mut stmt = self.0.prepare("SELECT board,switches,qty FROM mounts")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let (b, s, n) = (
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
            );
            items
                .get_mut(&b)
                .ok_or("키보드 연결 오류")?
                .mounted
                .insert(s, n);
            items
                .get_mut(&s)
                .ok_or("장착 부품 연결 오류")?
                .mounted
                .insert(b, n);
        }
        let mut stmt = self.0.prepare("SELECT board,caps FROM keycap_links")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let (b, k) = (row.get::<_, i64>(0)?, row.get::<_, i64>(1)?);
            items
                .get_mut(&b)
                .ok_or("키보드 연결 오류")?
                .cap_links
                .insert(k);
            items
                .get_mut(&k)
                .ok_or("키캡 연결 오류")?
                .cap_links
                .insert(b);
        }
        crate::manual_switch::resolve_pending(&mut items);
        Ok(items.into_values().rev().collect())
    }

    pub fn photo(&self, id: i64) -> Result<Option<Vec<u8>>> {
        Ok(self
            .0
            .query_row("SELECT photo FROM items WHERE id=?", [id], |r| r.get(0))?)
    }

    pub fn history(&self, board: i64) -> Result<Vec<(String, String)>> {
        let mut stmt = self.0.prepare(
            "SELECT datetime(saved_at,'localtime'), summary
             FROM build_history WHERE board=? ORDER BY id DESC",
        )?;
        Ok(stmt
            .query_map([board], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn groups(&self) -> Result<Vec<(Category, String)>> {
        let mut stmt = self
            .0
            .prepare("SELECT category,name FROM subgroups ORDER BY name")?;
        let mut rows = stmt.query([])?;
        let mut groups = Vec::new();
        while let Some(row) = rows.next()? {
            groups.push((
                serde_json::from_str(&row.get::<_, String>(0)?)?,
                row.get(1)?,
            ));
        }
        Ok(groups)
    }

    pub fn save(&mut self, item: &Item, photo: Option<&[u8]>) -> Result<i64> {
        let tx = self.0.transaction()?;
        let linked = crate::manual_switch::prepare(&tx, item)?;
        let id = Self::save_with_disposal(&tx, linked.as_ref().unwrap_or(item), photo)?;
        tx.commit()?;
        Ok(id)
    }

    pub fn save_prebuilt(
        &mut self,
        board: &Item,
        photo: Option<&[u8]>,
        switch: &crate::prebuilt::Prebuilt,
    ) -> Result<i64> {
        if board.category != Category::Keyboard || board.id.is_some() {
            return Err("기본 스위치는 새 키보드를 등록할 때만 추가할 수 있습니다.".into());
        }
        if switch.name.trim().is_empty() || !(1..=999_999).contains(&switch.count) {
            return Err("기본 스위치 이름과 장착 수량을 입력해 주세요.".into());
        }

        // 완제 구매가는 키보드에만 남기고, 동봉된 스위치는 별도 재고로 관리한다.
        let mut batch = Item::new(Category::Switch);
        batch.name = switch.name.trim().to_owned();
        batch.maker = switch.maker.trim().to_owned();
        batch.quantity = switch.count;
        batch.currency.clone_from(&board.currency);
        let tx = self.0.transaction()?;
        for &id in board.mounted.keys() {
            if read_info(&tx, id)?.category != Category::Accessory {
                return Err("기존 스위치 연결과 기본 스위치 등록 중 하나를 선택해 주세요.".into());
            }
        }
        let sid = Self::save_item(&tx, &batch, None)?;
        let mut linked = board.clone();
        linked.switch_name.clear();
        linked.pending_switch_id = None;
        linked.mounted.insert(sid, switch.count);
        let id = Self::save_with_disposal(&tx, &linked, photo)?;
        tx.commit()?;
        Ok(id)
    }

    fn save_with_disposal(
        tx: &rusqlite::Transaction<'_>,
        draft: &Item,
        photo: Option<&[u8]>,
    ) -> Result<i64> {
        let previous = draft.id.map(|id| read_info(tx, id)).transpose()?;
        let was_disposed = previous.as_ref().is_some_and(Item::disposed);
        if !was_disposed && !draft.disposed() {
            return Self::save_item(tx, draft, photo);
        }
        let mut item = draft.clone();
        item.disposal_parts = previous.map(|old| old.disposal_parts).unwrap_or_default();
        if item.category != Category::Keyboard {
            if item.disposed()
                && (!item.mounted.is_empty()
                    || !item.cap_links.is_empty()
                    || !item.pending_boards.is_empty())
            {
                return Err("장착 중인 부품은 먼저 키보드에서 분리해 주세요.".into());
            }
            return Self::save_item(tx, &item, photo);
        }
        if was_disposed && (!item.mounted.is_empty() || !item.cap_links.is_empty()) {
            return Err("처분을 취소한 뒤 장착할 수 있습니다.".into());
        }
        if !was_disposed {
            // 장착 수량과 재고를 먼저 검증하고 처분 직전 빌드를 이력에 남긴다.
            let amount = item.disposal_price.take();
            let id = Self::save_item(tx, &item, photo)?;
            item.id = Some(id);
            item.disposal_price = amount;
            item.pending_switch_id = None;
            item.disposal_parts = std::mem::take(&mut item.mounted)
                .into_iter()
                .chain(
                    std::mem::take(&mut item.cap_links)
                        .into_iter()
                        .map(|key| (key, 1)),
                )
                .collect();
        }
        if was_disposed != item.disposed() {
            for &(id, n) in &item.disposal_parts {
                let mut part = read_info(tx, id)?;
                if part.disposed() || !(1..=999999).contains(&n) {
                    return Err("처분된 부품의 상태를 먼저 확인해 주세요.".into());
                }
                match part.category {
                    Category::Keycaps if n == 1 => {
                        if was_disposed {
                            item.cap_links.insert(id);
                        }
                    }
                    Category::Switch | Category::Accessory => {
                        if was_disposed {
                            item.mounted.insert(id, n);
                        }
                    }
                    _ => return Err("장착 대상을 확인해 주세요.".into()),
                }
                part.quantity = part
                    .quantity
                    .checked_add(if was_disposed { n } else { -n })
                    .ok_or("보유 수량을 확인해 주세요.")?;
                part.validate()?;
                tx.execute(
                    "UPDATE items SET info=? WHERE id=?",
                    params![serde_json::to_string(&part)?, id],
                )?;
            }
            if was_disposed {
                item.disposal_parts.clear();
            }
        }
        Self::save_item(tx, &item, photo)
    }

    pub(crate) fn save_item(
        tx: &rusqlite::Transaction<'_>,
        item: &Item,
        photo: Option<&[u8]>,
    ) -> Result<i64> {
        item.validate()?;
        if item.disposed() && (!item.mounted.is_empty() || !item.cap_links.is_empty()) {
            return Err("장착 중인 부품은 먼저 키보드에서 분리해 주세요.".into());
        }
        // 부품을 다른 키보드로 옮기면 기존 키보드와 새 키보드 양쪽이 바뀐다.
        // 기록 기능 도입 전의 구성도 잃지 않도록 변경 전에 한 번 보존한다.
        let mut boards = affected_boards(tx, item)?;
        for &board in &boards {
            record_build(tx, board)?;
        }
        let info = serde_json::to_string(item)?;
        if !item.subgroup.is_empty() {
            tx.execute(
                "INSERT OR IGNORE INTO subgroups VALUES (?,?)",
                params![serde_json::to_string(&item.category)?, item.subgroup],
            )?;
        }
        let id = if let Some(id) = item.id {
            let old = read_info(tx, id)?;
            if old.category != item.category {
                return Err("저장한 품목의 분류는 변경할 수 없습니다.".into());
            }
            tx.execute(
                "UPDATE items SET info=?,photo=? WHERE id=?",
                params![info, photo, id],
            )?;
            tx.execute("DELETE FROM mounts WHERE board=?1 OR switches=?1", [id])?;
            id
        } else {
            tx.execute(
                "INSERT INTO items(info,photo) VALUES (?,?)",
                params![info, photo],
            )?;
            tx.last_insert_rowid()
        };
        // 기존 DB와 호환되도록 switches 열에 스위치와 액세서리의 품목 ID를 저장한다.
        for (&other, &n) in &item.mounted {
            let (b, s) = if item.category == Category::Keyboard {
                (id, other)
            } else {
                (other, id)
            };
            let part = read_info(tx, s)?;
            let board = read_info(tx, b)?;
            if !matches!(part.category, Category::Switch | Category::Accessory)
                || board.category != Category::Keyboard
                || board.disposed()
                || part.disposed()
            {
                return Err("장착 대상을 확인해 주세요.".into());
            }
            let used: i64 = tx.query_row(
                "SELECT COALESCE(SUM(qty),0) FROM mounts WHERE switches=?",
                [s],
                |r| r.get(0),
            )?;
            if used + n > part.quantity {
                return Err(
                    crate::i18n::tr("{name}의 장착 가능 수량은 {count}개입니다.")
                        .replace("{count}", &(part.quantity - used).to_string())
                        .replace("{name}", &part.name)
                        .into(),
                );
            }
            tx.execute("INSERT INTO mounts VALUES (?,?,?)", [b, s, n])?;
            if item.category == Category::Switch {
                tx.execute("UPDATE items SET info=json_remove(json_set(info,'$.switch_name',''),'$.pending_switch_id')
                    WHERE id=? AND json_extract(info,'$.pending_switch_id') IS NOT NULL",[b])?;
            }
        }
        // 기존 gallery.board 열은 모든 분류의 items.id를 참조한다.
        crate::gallery::save(tx, id, item)?;
        // 키캡 쪽에서는 연결을 조회만 한다. 키보드에서만 관계를 갱신한다.
        if item.category == Category::Keyboard {
            boards.insert(id);
            if item.cap_links.len() > 1 {
                return Err("키캡 한 세트를 선택해 주세요.".into());
            }
            tx.execute("DELETE FROM keycap_links WHERE board=?", [id])?;
            if let Some(&caps) = item.cap_links.first() {
                let set = read_info(tx, caps)?;
                let used: i64 = tx.query_row(
                    "SELECT COUNT(*) FROM keycap_links WHERE caps=?",
                    [caps],
                    |r| r.get(0),
                )?;
                if set.category != Category::Keycaps || set.disposed() || used >= set.quantity {
                    return Err("장착 가능한 키캡 세트가 없습니다.".into());
                }
                tx.execute("INSERT INTO keycap_links VALUES (?,?)", [id, caps])?;
            }
        } else if item.category == Category::Keycaps {
            let used: i64 = tx.query_row(
                "SELECT COUNT(*) FROM keycap_links WHERE caps=?",
                [id],
                |r| r.get(0),
            )?;
            if item.quantity < used || (item.disposed() && used > 0) {
                return Err("장착 중인 키캡 세트 수보다 적게 저장할 수 없습니다.".into());
            }
        }
        for board in boards {
            record_build(tx, board)?;
        }
        Ok(id)
    }

    pub fn delete(&self, id: i64) -> Result<()> {
        if self
            .0
            .prepare("SELECT 1 FROM items WHERE json_extract(info,'$.pending_switch_id')=?")?
            .exists([id])?
        {
            return Err("키보드에서 직접 입력한 스위치 이름을 먼저 지워 주세요.".into());
        }
        if self
            .load()?
            .iter()
            .any(|i| i.disposal_parts.iter().any(|&(part, _)| part == id))
        {
            return Err("처분 취소에 필요한 부품은 삭제할 수 없습니다.".into());
        }
        if self.0.execute(
            "DELETE FROM items WHERE id=?1 AND NOT EXISTS
            (SELECT 1 FROM mounts WHERE board=?1 OR switches=?1) AND NOT EXISTS
            (SELECT 1 FROM keycap_links WHERE board=?1 OR caps=?1)",
            [id],
        )? == 0
        {
            return Err(
                "키보드에서 연결된 키캡, 스위치 또는 액세서리를 해제하고 저장한 뒤 삭제해 주세요."
                    .into(),
            );
        }
        Ok(())
    }
}

fn affected_boards(db: &Connection, item: &Item) -> Result<BTreeSet<i64>> {
    if item.category == Category::Keyboard {
        return Ok(item.id.into_iter().collect());
    }
    let mut boards: BTreeSet<i64> = item.mounted.keys().copied().collect();
    if let Some(id) = item.id {
        let mut stmt = db.prepare_cached(
            "SELECT board FROM mounts WHERE switches=?1
            UNION SELECT board FROM keycap_links WHERE caps=?1",
        )?;
        for row in stmt.query_map([id], |r| r.get::<_, i64>(0))? {
            boards.insert(row?);
        }
    }
    Ok(boards)
}

fn record_build(db: &Connection, board: i64) -> Result<()> {
    let item = read_info(db, board)?;
    if item.category != Category::Keyboard {
        return Err("장착할 키보드를 확인해 주세요.".into());
    }
    let mut fields = vec![format!("{} {}", item.maker, item.name).trim().to_owned()];
    for (label, value) in [
        ("배열", item.spec),
        ("하우징", item.variant),
        ("색상", item.color),
        ("결합", item.mount),
        ("보강판", item.plate),
        ("튜닝", item.tuning),
    ] {
        if !value.trim().is_empty() {
            fields.push(format!("{label} {value}"));
        }
    }
    // 이름과 수량을 이 시점에 복사하므로 나중에 부품을 수정하거나 삭제해도 이력은 유지된다.
    let mut stmt = db.prepare_cached(
        "SELECT i.id,i.info,p.qty FROM (
           SELECT switches AS part,qty FROM mounts WHERE board=?1
           UNION ALL SELECT caps,NULL FROM keycap_links WHERE board=?1
         ) p JOIN items i ON i.id=p.part ORDER BY i.id",
    )?;
    let mut rows = stmt.query([board])?;
    let mut has_caps = false;
    let mut has_switch = false;
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(0)?;
        let part: Item = serde_json::from_str(&row.get::<_, String>(1)?)?;
        let qty = row
            .get::<_, Option<i64>>(2)?
            .map(|q| format!(" × {q}개"))
            .unwrap_or_default();
        has_caps |= part.category == Category::Keycaps;
        has_switch |= part.category == Category::Switch;
        let name = format!("{} {}", part.maker, part.name);
        fields.push(format!(
            "{} {} (#{id}){qty}",
            part.category.label(),
            name.trim()
        ));
    }
    if !has_caps && !item.keycaps.trim().is_empty() {
        fields.push(format!("키캡 {}", item.keycaps));
    }
    if !has_switch && !item.switch_name.trim().is_empty() {
        fields.push(format!("스위치 {}", item.switch_name));
    }
    // 직전 구성과만 비교해 과거 조합으로 되돌리는 경우에도 새 이력을 남긴다.
    db.execute("INSERT INTO build_history(board,summary)
        SELECT ?1,?2 WHERE (SELECT summary FROM build_history WHERE board=?1 ORDER BY id DESC LIMIT 1) IS NOT ?2",
        params![board,fields.join(" · ")])?;
    Ok(())
}

pub(crate) fn read_info(db: &Connection, id: i64) -> Result<Item> {
    let json: String = db.query_row("SELECT info FROM items WHERE id=?", [id], |r| r.get(0))?;
    Ok(serde_json::from_str(&json)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prebuilt::Prebuilt;

    #[test]
    fn mac_storage_is_in_the_users_application_support_directory() -> Result<()> {
        let home = std::env::temp_dir().join("Keyfolio 사용자");
        assert_eq!(
            Store::mac_data_dir(&home)?.join("collection.sqlite3"),
            home.join("Library/Application Support/Keyfolio/data/collection.sqlite3"),
        );
        assert!(Store::mac_data_dir(std::path::Path::new("")).is_err());
        assert!(Store::mac_data_dir(std::path::Path::new("relative")).is_err());
        Ok(())
    }

    #[test]
    fn portable_database_and_settings_follow_the_executable() -> Result<()> {
        let nonce: String =
            Connection::open_in_memory()?
                .query_row("SELECT hex(randomblob(12))", [], |r| r.get(0))?;
        let root = std::env::temp_dir().join(format!("keyfolio-portable-{nonce}"));
        let app = root.join("휴대용 앱");
        let moved = root.join("moved");
        let path = "data/collection.sqlite3";
        let mut store = Store::open_beside(&app.join("keyfolio.exe"))?;
        assert!(app.join(path).is_file());
        let mut pref = crate::settings::Preferences::load(&store);
        pref.currency = "USD".into();
        pref.tutorial_seen = true;
        pref.save(&store)?;
        let mut item = Item::new(Category::Keyboard);
        item.name = "Portable".into();
        store.save(&item, None)?;
        drop(store);
        std::fs::rename(&app, &moved)?;
        let store = Store::open_beside(&moved.join("keyfolio.exe"))?;
        assert!(crate::settings::Preferences::load(&store) == pref);
        assert_eq!(store.load()?[0].name, "Portable");
        assert!(!app.exists());
        drop(store);
        std::fs::remove_file(moved.join(path))?;
        std::fs::remove_dir(moved.join("data"))?;
        std::fs::remove_dir(moved)?;
        std::fs::remove_dir(root)?;
        Ok(())
    }

    #[test]
    fn history_retains_names_and_follows_mounts_in_both_directions() -> Result<()> {
        let mut store = Store::init(Connection::open_in_memory()?)?;
        let mut board = Item::new(Category::Keyboard);
        board.name = "1번".into();
        let first = store.save(&board, None)?;
        board.name = "2번".into();
        let second = store.save(&board, None)?;
        let mut batch = Item::new(Category::Switch);
        batch.name = "기본축".into();
        batch.quantity = 67;
        batch.mounted.insert(first, 67);
        batch.id = Some(store.save(&batch, None)?);
        let initial = store.history(first)?;
        assert_eq!(initial.len(), 2);
        assert!(initial[0].1.contains("기본축") && initial[0].1.contains("67개"));
        assert_eq!(initial[1].1, "1번");
        batch.notes = "판매자 변경".into();
        store.save(&batch, None)?;
        assert_eq!(store.history(first)?, initial);
        batch.name = "수정축".into();
        store.save(&batch, None)?;
        batch.mounted.clear();
        batch.mounted.insert(second, 67);
        store.save(&batch, None)?;
        let snapshots = store.history(first)?;
        assert_eq!(snapshots.len(), 4);
        assert_eq!(snapshots[0].1, "1번");
        assert!(snapshots[1].1.contains("수정축"));
        assert_eq!(snapshots[2], initial[0]);
        assert_eq!(store.history(second)?.len(), 2);
        board.id = Some(second);
        board.tuning = "풀폼".into();
        store.save(&board, None)?;
        store.delete(batch.id.unwrap())?;
        let snapshots = store.history(second)?;
        assert!(snapshots[0].1.contains("풀폼"));
        assert!(snapshots[1].1.contains("수정축"));
        Ok(())
    }

    #[test]
    fn history_preserves_legacy_builds_and_rolls_back_on_failure() -> Result<()> {
        let mut store = Store::init(Connection::open_in_memory()?)?;
        let mut caps = Item::new(Category::Keycaps);
        caps.name = "첫 키캡".into();
        caps.id = Some(store.save(&caps, None)?);
        let mut board = Item::new(Category::Keyboard);
        board.name = "완제".into();
        board.cap_links.insert(caps.id.unwrap());
        let id = store.save(&board, None)?;
        // 기록 기능이 없던 버전에서 등록한 품목과 같은 상태를 만든다.
        store.0.execute("DELETE FROM build_history", [])?;
        caps.name = "새 키캡".into();
        store.save(&caps, None)?;
        let snapshots = store.history(id)?;
        assert_eq!(snapshots.len(), 2);
        assert!(snapshots[1].1.contains("첫 키캡"));
        assert!(snapshots[0].1.contains("새 키캡"));
        board.id = Some(id);
        board.cap_links.insert(999);
        assert!(store.save(&board, None).is_err());
        assert_eq!(store.history(id)?, snapshots);
        Ok(())
    }

    #[test]
    fn prebuilt_registers_once_and_returns_detached_switches() -> Result<()> {
        let mut store = Store::init(Connection::open_in_memory()?)?;
        let mut board = Item::new(Category::Keyboard);
        board.name = "완제".into();
        board.price = Some(990_000);
        board.currency = "USD".into();
        let included = Prebuilt {
            name: "리니어".into(),
            maker: "제조사".into(),
            count: 87,
        };
        let bid = store.save_prebuilt(&board, Some(&[3, 2, 1]), &included)?;
        assert_eq!(store.photo(bid)?, Some(vec![3, 2, 1]));
        let rows = store.load()?;
        let mut board = rows.iter().find(|r| r.id == Some(bid)).unwrap().clone();
        let batch = rows
            .iter()
            .find(|r| r.category == Category::Switch)
            .unwrap();
        let sid = batch.id.unwrap();
        assert_eq!(
            (&batch.name, &batch.maker),
            (&included.name, &included.maker)
        );
        assert_eq!(batch.price, None);
        assert_eq!(batch.quantity, 87);
        assert_eq!(batch.remaining(), 0);
        assert_eq!(batch.mounted[&bid], 87);
        assert_eq!(board.mounted[&sid], 87);
        assert!(store.save_prebuilt(&board, None, &included).is_err());
        store.save(&board, None)?;
        assert_eq!(store.load()?.len(), 2);

        board.mounted.insert(sid, 67);
        store.save(&board, None)?;
        let batch = store
            .load()?
            .into_iter()
            .find(|r| r.id == Some(sid))
            .unwrap();
        assert_eq!(batch.remaining(), 20);
        let mut other = Item::new(Category::Keyboard);
        other.name = "다른 키보드".into();
        other.mounted.insert(sid, 17);
        store.save(&other, None)?;
        let batch = store
            .load()?
            .into_iter()
            .find(|r| r.id == Some(sid))
            .unwrap();
        assert_eq!(batch.quantity, 87);
        assert_eq!(batch.remaining(), 3);
        assert_eq!(batch.mounted.len(), 2);
        Ok(())
    }

    #[test]
    fn prebuilt_rejects_ambiguous_stock_and_rolls_back_on_board_error() -> Result<()> {
        let mut store = Store::init(Connection::open_in_memory()?)?;
        let mut board = Item::new(Category::Keyboard);
        board.name = "완제".into();
        let mut batch = Prebuilt {
            name: "택타일".into(),
            ..Default::default()
        };
        assert!(store.save_prebuilt(&board, None, &batch).is_err());
        batch.count = 68;
        board.cap_links.insert(999);
        assert!(store.save_prebuilt(&board, None, &batch).is_err());
        assert!(store.load()?.is_empty());
        board.cap_links.clear();
        let mut existing = Item::new(Category::Switch);
        existing.name = "리니어".into();
        existing.quantity = 68;
        let existing_id = store.save(&existing, None)?;
        board.mounted.insert(existing_id, 68);
        assert!(store.save_prebuilt(&board, None, &batch).is_err());
        assert_eq!(store.load()?.len(), 1);
        Ok(())
    }

    #[test]
    fn accessories_share_build_but_keep_independent_inventory() -> Result<()> {
        let mut store = Store::init(Connection::open_in_memory()?)?;
        let mut part = Item::new(Category::Accessory);
        part.name = "스테빌".into();
        part.quantity = 5;
        let aid = store.save(&part, None)?;
        let mut board = Item::new(Category::Keyboard);
        board.name = "완제".into();
        board.mounted.insert(aid, 4);
        let included = Prebuilt {
            name: "리니어".into(),
            count: 87,
            ..Default::default()
        };
        let bid = store.save_prebuilt(&board, None, &included)?;
        let rows = store.load()?;
        let mut part = rows.iter().find(|i| i.id == Some(aid)).unwrap().clone();
        assert_eq!(part.remaining(), 1);
        assert_eq!(part.mounted[&bid], 4);
        assert_eq!(
            rows.iter()
                .find(|i| i.id == Some(bid))
                .unwrap()
                .mounted
                .len(),
            2
        );
        assert!(store.delete(aid).is_err());
        board.mounted.insert(aid, 2);
        assert!(store.save(&board, None).is_err());
        part.quantity = 3;
        assert!(store.save(&part, None).is_err());
        part.quantity = 5;
        part.mounted.clear();
        store.save(&part, None)?;
        let rows = store.load()?;
        assert_eq!(
            rows.iter().find(|i| i.id == Some(aid)).unwrap().remaining(),
            5
        );
        assert_eq!(
            rows.iter()
                .find(|i| i.id == Some(bid))
                .unwrap()
                .mounted
                .values()
                .copied()
                .collect::<Vec<_>>(),
            vec![87]
        );
        Ok(())
    }

    #[test]
    fn shared_inventory_is_atomic() -> Result<()> {
        let mut store = Store::init(Connection::open_in_memory()?)?;
        let mut switches = Item::new(Category::Switch);
        switches.name = "리니어".into();
        switches.quantity = 100;
        let sid = store.save(&switches, None)?;
        let mut board = Item::new(Category::Keyboard);
        board.name = "첫 번째".into();
        board.modes = [true; 3];
        board.mounted.insert(sid, 67);
        let bid = store.save(&board, Some(&[1, 2, 3]))?;
        board.name = "두 번째".into();
        assert!(store.save(&board, None).is_err());
        let records = store.load()?;
        assert_eq!(records.len(), 2);
        assert_eq!(store.photo(bid)?, Some(vec![1, 2, 3]));
        assert!(records[0].matches("트라이모드 유선 동글 블루투스"));
        let mut s = records[1].clone();
        assert_eq!(s.remaining(), 33);
        assert!(store.delete(bid).is_err());
        assert!(store.delete(sid).is_err());
        s.mounted.clear();
        store.save(&s, None)?;
        store.delete(bid)?;
        assert_eq!(store.load()?[0].remaining(), 100);
        Ok(())
    }
}
