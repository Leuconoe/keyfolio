use crate::model::{Category, Item};
use rusqlite::{Connection, params};
use std::{collections::BTreeMap, error::Error};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub struct Store(Connection);

impl Store {
    pub fn open() -> Result<Self> {
        let dir = dirs::data_local_dir()
            .ok_or("로컬 저장 경로를 찾을 수 없습니다.")?
            .join("KeyboardsManager");
        std::fs::create_dir_all(&dir)?;
        Self::init(Connection::open(dir.join("collection.sqlite3"))?)
    }

    pub(crate) fn init(db: Connection) -> Result<Self> {
        db.execute_batch(
            "PRAGMA foreign_keys=ON;
          CREATE TABLE IF NOT EXISTS items(
            id INTEGER PRIMARY KEY AUTOINCREMENT, info TEXT NOT NULL, photo BLOB
          );
          CREATE TABLE IF NOT EXISTS subgroups(
            category TEXT NOT NULL, name TEXT NOT NULL, PRIMARY KEY(category,name)
          );
          CREATE TABLE IF NOT EXISTS mounts(
            board INTEGER NOT NULL REFERENCES items(id) ON DELETE RESTRICT,
            switches INTEGER NOT NULL REFERENCES items(id) ON DELETE RESTRICT,
            qty INTEGER NOT NULL CHECK(qty>0),
            PRIMARY KEY(board,switches)
          );",
        )?;
        Ok(Self(db))
    }

    pub fn load(&self) -> Result<Vec<Item>> {
        let mut items = BTreeMap::new();
        let mut stmt = self.0.prepare("SELECT id, info FROM items")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let id: i64 = row.get(0)?;
            let mut item: Item = serde_json::from_str(&row.get::<_, String>(1)?)?;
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
                .ok_or("스위치 연결 오류")?
                .mounted
                .insert(b, n);
        }
        Ok(items.into_values().rev().collect())
    }

    pub fn photo(&self, id: i64) -> Result<Option<Vec<u8>>> {
        Ok(self
            .0
            .query_row("SELECT photo FROM items WHERE id=?", [id], |r| r.get(0))?)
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
        item.validate()?;
        let tx = self.0.transaction()?;
        let info = serde_json::to_string(item)?;
        if !item.subgroup.is_empty() {
            tx.execute(
                "INSERT OR IGNORE INTO subgroups VALUES (?,?)",
                params![serde_json::to_string(&item.category)?, item.subgroup],
            )?;
        }
        let id = if let Some(id) = item.id {
            let old = read_info(&tx, id)?;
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
        // 양쪽 편집 화면에서 변경하더라도 한 관계는 한 번만 저장한다.
        for (&other, &n) in &item.mounted {
            let (b, s) = if item.category == Category::Keyboard {
                (id, other)
            } else {
                (other, id)
            };
            let switches = read_info(&tx, s)?;
            if switches.category != Category::Switch
                || read_info(&tx, b)?.category != Category::Keyboard
            {
                return Err("장착 대상을 확인해 주세요.".into());
            }
            let used: i64 = tx.query_row(
                "SELECT COALESCE(SUM(qty),0) FROM mounts WHERE switches=?",
                [s],
                |r| r.get(0),
            )?;
            if used + n > switches.quantity {
                return Err(format!(
                    "{}의 장착 가능 수량은 {}개입니다.",
                    switches.name,
                    switches.quantity - used
                )
                .into());
            }
            tx.execute("INSERT INTO mounts VALUES (?,?,?)", [b, s, n])?;
        }
        tx.commit()?;
        Ok(id)
    }

    pub fn delete(&self, id: i64) -> Result<()> {
        if self.0.execute(
            "DELETE FROM items WHERE id=?1 AND NOT EXISTS
            (SELECT 1 FROM mounts WHERE board=?1 OR switches=?1)",
            [id],
        )? == 0
        {
            return Err("장착 수량을 모두 0으로 저장한 다음 삭제해 주세요.".into());
        }
        Ok(())
    }
}
fn read_info(db: &Connection, id: i64) -> Result<Item> {
    let json: String = db.query_row("SELECT info FROM items WHERE id=?", [id], |r| r.get(0))?;
    Ok(serde_json::from_str(&json)?)
}

#[cfg(test)]
mod tests {
    use super::*;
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
