PRAGMA foreign_keys=ON;
          CREATE TABLE IF NOT EXISTS items(
            id INTEGER PRIMARY KEY AUTOINCREMENT, info TEXT NOT NULL, photo BLOB
          );
          CREATE TABLE IF NOT EXISTS gallery(board INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE, photo BLOB NOT NULL);
          CREATE TABLE IF NOT EXISTS preferences(key TEXT PRIMARY KEY, value TEXT NOT NULL);
          CREATE TABLE IF NOT EXISTS collection_meta(key TEXT PRIMARY KEY, value TEXT NOT NULL);
          INSERT OR IGNORE INTO collection_meta VALUES('notion_origin', lower(hex(randomblob(16))));
          CREATE TABLE IF NOT EXISTS subgroups(
            category TEXT NOT NULL, name TEXT NOT NULL, PRIMARY KEY(category,name)
          );
          CREATE TABLE IF NOT EXISTS keycap_links(
            board INTEGER PRIMARY KEY REFERENCES items(id) ON DELETE RESTRICT,
            caps INTEGER NOT NULL REFERENCES items(id) ON DELETE RESTRICT
          );
          CREATE TABLE IF NOT EXISTS build_history(
            id INTEGER PRIMARY KEY,
            board INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
            saved_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            summary TEXT NOT NULL
          );
          CREATE INDEX IF NOT EXISTS history_by_board ON build_history(board,id);
          CREATE TABLE IF NOT EXISTS mounts(
            board INTEGER NOT NULL REFERENCES items(id) ON DELETE RESTRICT,
            switches INTEGER NOT NULL REFERENCES items(id) ON DELETE RESTRICT,
            qty INTEGER NOT NULL CHECK(qty>0),
            PRIMARY KEY(board,switches)
          );
