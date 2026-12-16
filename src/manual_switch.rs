use crate::{Category, Item, Store, store::read_info};
use rusqlite::{Transaction, params};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    error::Error,
    path::Path,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn key(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

pub fn resolve_pending(items: &mut BTreeMap<i64, Item>) {
    let pending: Vec<_> = items
        .iter()
        .filter_map(|(&id, i)| Some((id, i.pending_switch_id?)))
        .collect();
    for (board, sid) in pending {
        if items[&board].category != Category::Keyboard
            || !items
                .get(&sid)
                .is_some_and(|s| s.category == Category::Switch)
        {
            items.get_mut(&board).unwrap().pending_switch_id = None;
            continue;
        }
        let name = items[&sid].name.clone();
        items.get_mut(&board).unwrap().switch_name = name;
        if !items[&board].disposed() {
            items.get_mut(&sid).unwrap().pending_boards.insert(board);
        }
    }
}

fn new_batch(tx: &Transaction<'_>, board: &Item, qty: i64) -> Result<i64> {
    let mut batch = Item::new(Category::Switch);
    batch.name = board.switch_name.trim().into();
    batch.currency.clone_from(&board.currency);
    batch.quantity = qty;
    batch.manual_batch = true;
    Store::save_item(tx, &batch, None)
}

// 직접 입력은 새로 보유하게 된 수량이다. 별도 구매 내역이 있는 동명 재고는 건드리지 않는다.
pub fn prepare(tx: &Transaction<'_>, item: &Item) -> Result<Option<Item>> {
    if item.category != Category::Keyboard || item.manual_count == 0 {
        return Ok(None);
    }
    let n = item.manual_count;
    if !(1..=999999).contains(&n) || item.switch_name.trim().is_empty() {
        return Err("기본 스위치 이름과 장착 수량을 입력해 주세요.".into());
    }
    for &id in item.mounted.keys() {
        if read_info(tx, id)?.category != Category::Accessory {
            return Err("장착 대상을 확인해 주세요.".into());
        }
    }
    let name = key(&item.switch_name);
    let mut found = None;
    let mut stmt = tx.prepare(
        "SELECT id,json_extract(info,'$.name') FROM items
        WHERE json_extract(info,'$.manual_batch')=1 AND json_extract(info,'$.category')='Switch'
        AND json_extract(info,'$.disposal_price') IS NULL ORDER BY id DESC",
    )?;
    for row in stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
        let (id, s) = row?;
        if key(&s) == name {
            found = Some(id);
            if Some(id) == item.pending_switch_id {
                break;
            }
        }
    }
    let id = if let Some(id) = found {
        let mut batch = read_info(tx, id)?;
        batch.quantity = batch
            .quantity
            .checked_add(n)
            .ok_or("보유 수량을 확인해 주세요.")?;
        batch.validate()?;
        tx.execute(
            "UPDATE items SET info=? WHERE id=?",
            params![serde_json::to_string(&batch)?, id],
        )?;
        id
    } else {
        new_batch(tx, item, n)?
    };
    let mut board = item.clone();
    board.pending_switch_id = None;
    board.switch_name.clear();
    board.manual_count = 0;
    board.mounted.insert(id, n);
    Ok(Some(board))
}

impl Store {
    pub fn load_collection(&mut self) -> Result<Vec<Item>> {
        let items = self.load()?;
        if self.migrate_switch_names(&items)? {
            self.load()
        } else {
            Ok(items)
        }
    }

    // v0.8.0에서 제거 검토. 백업 검증 및 동기화 해시 계산 중인 DB는 변경하지 않는다.
    fn migrate_switch_names(&mut self, items: &[Item]) -> Result<bool> {
        let mut candidates = items
            .iter()
            .filter(|i| {
                i.category == Category::Keyboard
                    && !i.disposed()
                    && i.pending_switch_id.is_none()
                    && !i.switch_name.trim().is_empty()
            })
            .peekable();
        if candidates.peek().is_none() {
            return Ok(false);
        }
        let switches: HashSet<_> = items
            .iter()
            .filter(|i| i.category == Category::Switch)
            .filter_map(|i| i.id)
            .collect();
        let mut targets: Vec<_> = candidates
            .filter(|i| !i.mounted.keys().any(|id| switches.contains(id)))
            .collect();
        if targets.is_empty() {
            return Ok(false);
        }
        if let Some(path) = self.0.path().filter(|p| !p.is_empty()) {
            let folder = Path::new(path)
                .parent()
                .ok_or("저장 경로 오류")?
                .join("backups");
            std::fs::create_dir_all(&folder)?;
            crate::drive::snapshot(self, &folder, "before-switch-migration")?;
        }
        let mut batches: HashMap<_, _> = items
            .iter()
            .filter(|i| i.category == Category::Switch && i.manual_batch && !i.disposed())
            .map(|i| (key(&i.name), i.id.unwrap()))
            .collect();
        let tx = self.0.transaction()?;
        targets.reverse();
        for board in targets {
            let name = key(&board.switch_name);
            let id = match batches.get(&name) {
                Some(id) => *id,
                None => {
                    let id = new_batch(&tx, board, 0)?;
                    batches.insert(name, id);
                    id
                }
            };
            tx.execute(
                "UPDATE items SET info=json_set(info,'$.pending_switch_id',?1) WHERE id=?2",
                params![id, board.id],
            )?;
        }
        tx.commit()?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;
    fn keyboard(name: &str, n: i64) -> Item {
        let mut board = Item::new(Category::Keyboard);
        board.name = "Demo".into();
        board.switch_name = name.into();
        board.manual_count = n;
        board
    }
    #[test]
    fn manual_counts_are_atomic_and_distinct_from_purchases() -> Result<()> {
        let mut db = Store::init(Connection::open_in_memory()?)?;
        let mut bought = Item::new(Category::Switch);
        bought.name = "Mint".into();
        bought.quantity = 90;
        let bought = db.save(&bought, None)?;
        let id = db.save(&keyboard("Mint", 67), None)?;
        db.save(&keyboard(" mint ", 87), None)?;
        let items = db.load_collection()?;
        let batch = items.iter().find(|item| item.manual_batch).unwrap();
        assert_eq!(
            (batch.quantity, batch.remaining(), batch.mounted[&id]),
            (154, 0, 67)
        );
        assert_eq!(
            items
                .iter()
                .find(|i| i.id == Some(bought))
                .unwrap()
                .quantity,
            90
        );
        let board = items.iter().find(|i| i.id == Some(id)).unwrap();
        db.save(board, None)?;
        let mut invalid = keyboard("Mint", 2);
        invalid.cap_links.insert(98765);
        assert!(db.save(&invalid, None).is_err());
        assert_eq!(db.load_collection()?, items);
        Ok(())
    }
    #[test]
    fn migrate_only_unlinked_names_once_then_confirm_quantity() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut db = Store::init(Connection::open(dir.path().join("demo.sqlite3"))?)?;
        let id = db.save(&keyboard("Light Blue", 0), Some(b"cover"))?;
        db.save(&keyboard("light  BLUE", 0), None)?;
        let mut sold = keyboard("Sold", 0);
        sold.disposal_price = Some(0);
        db.save(&sold, None)?;
        let items = db.load_collection()?;
        assert_eq!(items.len(), 4);
        assert_eq!(items, db.load_collection()?);
        assert_eq!(std::fs::read_dir(dir.path().join("backups"))?.count(), 1);
        let batch = items.iter().find(|i| i.manual_batch).unwrap();
        assert_eq!((batch.quantity, batch.pending_boards.len()), (0, 2));
        let sid = batch.id.unwrap();
        assert!(db.delete(sid).is_err());
        let mut board = items.iter().find(|i| i.id == Some(id)).unwrap().clone();
        assert_eq!(board.pending_switch_id, Some(sid));
        board.manual_count = 68;
        db.save(&board, db.photo(id)?.as_deref())?;
        let current = db.load_collection()?;
        let batch = current.iter().find(|i| i.manual_batch).unwrap();
        assert_eq!(
            (
                batch.quantity,
                batch.remaining(),
                batch.pending_boards.len()
            ),
            (68, 0, 1)
        );
        assert_eq!(batch.mounted[&id], 68);
        assert_eq!(db.photo(id)?.as_deref(), Some(b"cover".as_slice()));
        Ok(())
    }
}
