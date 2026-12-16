import { categories } from './shared.js';

// 한 번에 완성된 SQLite 파일 한 개를 저장한다. 다른 탭의 저장과 겹치면
// IndexedDB의 동일한 읽기·쓰기 트랜잭션에서 버전을 확인하고 교체를 중지한다.
async function openStorage() {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open('keyfolio-web', 1);
    request.onupgradeneeded = () => request.result.createObjectStore('collection');
    request.onerror = () => reject(new Error('이 브라우저에서 저장소를 열 수 없습니다.'));
    request.onsuccess = () => resolve(request.result);
  });
}

function snapshot(storage, bytes, revision) {
  return new Promise((resolve, reject) => {
    const tx = storage.transaction('collection', bytes ? 'readwrite' : 'readonly');
    const store = tx.objectStore('collection');
    const version = store.get('revision');
    const file = bytes ? null : store.get('sqlite');
    version.onsuccess = () => {
      if (!bytes) return;
      if ((version.result ?? 0) !== revision) {
        reject(new Error('다른 탭에서 변경했습니다. 새로고침한 뒤 다시 시도하세요.'));
        tx.abort();
        return;
      }
      store.put(bytes, 'sqlite');
      store.put(revision + 1, 'revision');
    };
    tx.onabort = () => reject(new Error('저장하지 못했습니다. 브라우저 저장 공간과 권한을 확인하세요.'));
    tx.oncomplete = () => resolve({ bytes: file?.result, revision: version.result ?? 0 });
  });
}

const rows = (db, sql, args) => db.exec(sql, args)[0]?.values ?? [];
const invalid = 'Keyfolio 백업 파일 형식이나 데이터가 올바르지 않습니다.';
const labels = new Map(Object.entries(categories));
const strings = [
  'name', 'maker', 'subgroup', 'spec', 'variant', 'bottom_out', 'mount', 'tuning', 'plate',
  'keycaps', 'switch_name', 'color', 'location', 'notes', 'seller', 'currency', 'purchase_date',
];
const validId = id => Number.isSafeInteger(id) && id > 0;
const validCount = n => validId(n) && n <= 999999;

function info(source) {
  const item = { quantity: 1, price: null, custom: false, extra: [], modes: [false, false, false] };
  for (const field of [...strings, 'category', ...Object.keys(item)]) {
    if (source[field] !== undefined) item[field] = source[field];
    else if (strings.includes(field)) item[field] = '';
  }
  if (!labels.has(item.category) || strings.some(k => typeof item[k] !== 'string') ||
      typeof item.custom !== 'boolean' || !Array.isArray(item.modes) || item.modes.length !== 3 ||
      item.modes.some(v => typeof v !== 'boolean') || !Array.isArray(item.extra) ||
      item.extra.some(pair => !Array.isArray(pair) || pair.length !== 2 || pair.some(v => typeof v !== 'string'))) {
    throw new Error(invalid);
  }
  if (source.pending_switch_id != null) {
    if (item.category !== 'Keyboard' || !validId(source.pending_switch_id)) throw new Error(invalid)
    item.pending_switch_id = source.pending_switch_id
  }
  if (source.manual_batch === true && item.category === 'Switch') item.manual_batch = true
  if (!item.name.trim()) throw new Error('품목명을 입력해 주세요.');
  if (item.category === 'Switch') {
    item.extra = item.extra.filter(([label, value]) => {
      const key = label.toLowerCase().replace(/\s/g, '').replace(/\(gf?\)$/, '');
      let field;
      if (['작동압', '입력압', 'actuationforce'].includes(key)) field = 'variant';
      else if (['바닥압', 'bottomoutforce', 'bottom-outforce'].includes(key)) field = 'bottom_out';
      else return true;
      if (!item[field].trim()) item[field] = value;
      return value.trim() !== '' && item[field].trim() !== value.trim();
    });
  }
  if (item.purchase_date) {
    const date = new Date(item.purchase_date + 'T00:00:00Z');
    if (!/^\d{4}-\d{2}-\d{2}$/.test(item.purchase_date) || item.purchase_date < '0001-01-01' ||
        !Number.isFinite(date.getTime()) || date.toISOString().slice(0, 10) !== item.purchase_date) {
      throw new Error('구매일자를 확인해 주세요.');
    }
  }
  const empty = item.quantity===0 && ['Switch','Accessory','Keycaps'].includes(item.category)
  if ((!empty && !validCount(item.quantity)) || (item.category === 'Keyboard' && item.quantity !== 1)) {
    throw new Error('보유 수량을 확인하세요. 키보드는 한 대씩 등록합니다.');
  }
  if (item.price !== null && (!Number.isSafeInteger(item.price) || item.price < 0)) {
    throw new Error('구매 금액은 0 이상이며 웹에서 정확하게 처리할 수 있는 범위여야 합니다.');
  }
  if (item.currency.length !== 3 || !/^[A-Z]{3}$/.test(item.currency)) {
    throw new Error('통화 코드는 USD처럼 영문 세 글자로 입력하세요.');
  }
  if (source.disposal_price != null) {
    if (!Number.isSafeInteger(source.disposal_price) || source.disposal_price<0) throw new Error('처분 금액을 확인하세요.')
    item.disposal_price=source.disposal_price
    item.disposal_currency=source.disposal_currency || item.currency
    if (typeof item.disposal_currency!=='string' || !/^[A-Z]{3}$/.test(item.disposal_currency)) throw new Error('처분 통화를 확인하세요.')
    if (source.disposal_parts != null) {
      const ids=new Set()
      if (item.category!=='Keyboard' || !Array.isArray(source.disposal_parts)) throw new Error(invalid)
      for (const pair of source.disposal_parts) {
        if (!Array.isArray(pair) || pair.length!==2 || !validId(pair[0]) || !validCount(pair[1]) || ids.has(pair[0])) throw new Error(invalid)
        ids.add(pair[0])
      }
      item.disposal_parts=source.disposal_parts
    }
  }
  return item;
}

function inventory(db) {
  const items = new Map();
  for (const [id, json, photo] of rows(db, 'SELECT id,info,photo IS NOT NULL FROM items ORDER BY id DESC')) {
    if (!validId(id)) throw new Error(invalid);
    const item = info(JSON.parse(json));
    items.set(id, { ...item, id, hasPhoto: !!photo, mounted: {}, cap_links: [], pending_boards: [] });
  }
  for (const [board, part, qty] of rows(db, 'SELECT board,switches,qty FROM mounts')) {
    const keyboard = items.get(board);
    const component = items.get(part);
    if (keyboard?.category !== 'Keyboard' || !['Switch', 'Accessory'].includes(component?.category) || !validCount(qty)) {
      throw new Error('장착 대상과 수량을 확인하세요.');
    }
    keyboard.mounted[part] = qty;
    component.mounted[board] = qty;
  }
  for (const [board, caps] of rows(db, 'SELECT board,caps FROM keycap_links')) {
    if (items.get(board)?.category !== 'Keyboard' || items.get(caps)?.category !== 'Keycaps') {
      throw new Error('연결할 키캡을 확인하세요.');
    }
    items.get(board).cap_links.push(caps);
    items.get(caps).cap_links.push(board);
  }
  for (const item of items.values()) {
    if (item.disposal_price!=null && (Object.keys(item.mounted).length || item.cap_links.length)) {
      throw new Error('장착 중인 부품은 먼저 키보드에서 분리해 주세요.')
    }
    for (const [part,n] of item.disposal_parts ?? []) {
      const kind=items.get(part)?.category
      if (!['Switch','Accessory','Keycaps'].includes(kind) || (kind==='Keycaps' && n!==1)) throw new Error(invalid)
    }
    if (item.pending_switch_id) {
      const batch = items.get(item.pending_switch_id)
      if (batch?.category !== 'Switch' || batch.disposal_price != null) throw new Error(invalid)
      item.switch_name = batch.name
      if (item.disposal_price == null) batch.pending_boards.push(item.id)
    }
    if (item.category === 'Keyboard') continue;
    const used = Object.values(item.mounted).reduce((a, b) => a + b, item.cap_links.length);
    if (used > item.quantity) throw new Error(`${item.name}의 장착 수량이 보유 수량을 초과했습니다.`);
  }
  return items;
}

function definitions(db) {
  if (rows(db, "SELECT 1 FROM sqlite_schema WHERE type IN ('trigger','view') LIMIT 1").length) throw new Error(invalid);
  const objects = rows(db, "SELECT name,sql FROM sqlite_schema WHERE sql IS NOT NULL AND name<>'sqlite_sequence'");
  return new Map(objects.map(([key, value]) => [key, value.replaceAll('\r\n', '\n')]));
}

function verify(db, expected) {
  db.run('PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON;');
  const schema = definitions(db);
  if (!['items', 'mounts', 'subgroups'].every(name => schema.has(name)) ||
      [...schema].some(([name, sql]) => expected.get(name) !== sql) ||
      rows(db, 'PRAGMA integrity_check')[0]?.[0] !== 'ok' || rows(db, 'PRAGMA foreign_key_check').length) {
    throw new Error(invalid);
  }
  // SQLite의 열 형식은 동적이다. 데스크톱에서도 사진과 사양을 읽을 수 있는지 살핀다.
  if (rows(db, "SELECT 1 FROM items WHERE typeof(info)<>'text' OR typeof(photo) NOT IN ('null','blob') LIMIT 1").length ||
      (schema.has('gallery') && rows(db, "SELECT 1 FROM gallery WHERE typeof(photo)<>'blob' LIMIT 1").length)) {
    throw new Error(invalid);
  }
  for (const [category, name] of rows(db, 'SELECT category,name FROM subgroups')) {
    if (!labels.has(JSON.parse(category)) || typeof name !== 'string') throw new Error(invalid);
  }
}

// 데스크톱의 record_build와 같은 순서와 문구로 기록해 왕복 후에도 중복을 피한다.
function record(db, items, id) {
  const fullName = item => `${item.maker} ${item.name}`.trim();
  const board = items.get(id);
  const fields = [fullName(board)];
  for (const [key, label] of Object.entries({
    spec: '배열', variant: '하우징', color: '색상', mount: '결합', plate: '보강판', tuning: '튜닝',
  })) {
    if (board[key].trim()) fields.push(`${label} ${board[key]}`);
  }
  const parts = [...Object.keys(board.mounted).map(Number), ...board.cap_links].sort((a, b) => a - b);
  for (const part of parts) {
    const item = items.get(part);
    const qty = board.mounted[part];
    fields.push(`${labels.get(item.category)} ${fullName(item)} (#${part})` + (qty ? ` × ${qty}개` : ''));
  }
  if (!board.cap_links.length && board.keycaps.trim()) fields.push(`키캡 ${board.keycaps}`);
  if (!parts.some(p => items.get(p).category === 'Switch') && board.switch_name.trim()) {
    fields.push(`스위치 ${board.switch_name}`);
  }
  db.run(`INSERT INTO build_history(board,summary)
    SELECT ?1,?2 WHERE (SELECT summary FROM build_history WHERE board=?1 ORDER BY id DESC LIMIT 1) IS NOT ?2`,
    [id, fields.join(' · ')]);
}

function changeStock(db,before,pairs,sign) {
  for (const [key,n] of pairs) {
    const part=before.get(key)
    if (!part || part.disposal_price!=null) throw new Error('처분된 부품의 상태를 먼저 확인해 주세요.')
    const updated=info({...part,quantity:part.quantity+sign*n})
    db.run('UPDATE items SET info=? WHERE id=?',[JSON.stringify(updated),key])
  }
}

const switchKey = name => name.trim().replace(/\s+/g,' ').toLowerCase()
function manualBatches(items) {
  const batches = new Map()
  for (const item of items.values()) {
    if (item.manual_batch && item.disposal_price == null) batches.set(switchKey(item.name), item)
  }
  return batches
}

function registerSwitch(db, items, batches, board, quantity) {
  const key = switchKey(board.switch_name)
  let batch = batches.get(key)
  const pending = items.get(board.pending_switch_id)
  if (pending?.manual_batch && pending.disposal_price == null && switchKey(pending.name) === key) batch = pending
  if (batch) {
    if (quantity) {
      batch.quantity += quantity
      db.run('UPDATE items SET info=? WHERE id=?',[JSON.stringify(info(batch)),batch.id])
    }
  } else {
    const entry = info({category:'Switch', name:board.switch_name.trim(), currency:board.currency, quantity, manual_batch:true})
    db.run('INSERT INTO items(info) VALUES(?)',[JSON.stringify(entry)])
    const id = rows(db,'SELECT last_insert_rowid()')[0][0]
    batch = {...entry, id, mounted:{}, cap_links:[], pending_boards:[]}
    items.set(id,batch)
    batches.set(key,batch)
  }
  return batch.id
}

// v0.8.0에서 이전 버전의 이름 전용 데이터 변환을 제거할지 검토한다.
function migrateSwitchNames(db, items) {
  let batches
  for (const board of items.values()) {
    if (board.category !== 'Keyboard' || board.disposal_price != null || board.pending_switch_id ||
        !board.switch_name.trim() || Object.keys(board.mounted).some(id => items.get(+id).category === 'Switch')) continue
    batches ??= manualBatches(items)
    board.pending_switch_id = registerSwitch(db,items,batches,board,0)
    db.run('UPDATE items SET info=? WHERE id=?',[JSON.stringify(info(board)),board.id])
  }
  return !!batches
}

function saveItem(db, source, photos) {
  const item = info({...source,disposal_parts:undefined});
  const board = item.category === 'Keyboard';
  const before = inventory(db);
  let id = source.id;
  const old = before.get(id);
  if (old?.pending_boards.length && item.disposal_price != null) throw new Error('키보드에서 직접 입력한 스위치 이름을 먼저 지워 주세요.')
  if (source.manual_count) {
    const n = source.manual_count
    const mounted = source.mounted ?? old?.mounted ?? {}
    if (!board || !validCount(n) || !item.switch_name.trim() || old?.disposal_price != null ||
        Object.keys(mounted).some(id=>before.get(+id)?.category !== 'Accessory')) throw new Error('스위치 이름과 장착 수량을 확인하세요.')
    const sid = registerSwitch(db,before,manualBatches(before),item,n)
    source = {...source, mounted:{...mounted,[sid]:n}}
    item.switch_name = ''
    delete item.pending_switch_id
  }
  const starting = board && old?.disposal_price==null && item.disposal_price!=null
  if (board && old?.disposal_price!=null) {
    if (source.cap_links?.length || Object.keys(source.mounted??{}).length) throw new Error('처분을 취소한 뒤 장착할 수 있습니다.')
    const pairs=old.disposal_parts ?? []
    if (item.disposal_price!=null) item.disposal_parts=pairs
    else {
      changeStock(db,before,pairs,1)
      source={...source,mounted:{},cap_links:[]}
      for (const [part,n] of pairs) {
        if (before.get(part).category==='Keycaps') source.cap_links.push(part)
        else source.mounted[part]=n
      }
    }
  }
  if (id != null && old?.category !== item.category) throw new Error('저장한 품목의 분류는 변경할 수 없습니다.');
  const affected = old ? (board ? [id] : [...old.cap_links, ...Object.keys(old.mounted).map(Number)]) : [];
  for (const b of affected) record(db, before, b);
  if (photos?.some(p => !(p instanceof Uint8Array) || !p.length)) throw new Error('사진을 확인하세요.');
  const json = JSON.stringify(starting ? {...item,disposal_price:null} : item);
  if (old) db.run('UPDATE items SET info=? WHERE id=?', [json, id]);
  else {
    db.run('INSERT INTO items(info) VALUES(?)', [json]);
    id = rows(db, 'SELECT last_insert_rowid()')[0][0];
    if (board) affected.push(id);
  }
  if (photos) {
    db.run('UPDATE items SET photo=? WHERE id=?', [photos[0] ?? null, id]);
    db.run('DELETE FROM gallery WHERE board=?', [id]);
    for (const bytes of photos.slice(1)) db.run('INSERT INTO gallery VALUES(?,?)', [id, bytes]);
  }
  if (item.subgroup) {
    db.run('INSERT OR IGNORE INTO subgroups VALUES (?,?)', [JSON.stringify(item.category), item.subgroup]);
  }
  if (board) {
    const caps = source.cap_links ?? old?.cap_links ?? [];
    if (caps.length > 1) throw new Error('키캡은 한 세트만 선택하세요.');
    db.run('DELETE FROM keycap_links WHERE board=?', [id]);
    if (caps.length) {
      if (before.get(caps[0])?.category !== 'Keycaps') throw new Error('연결할 키캡을 확인하세요.');
      db.run('INSERT INTO keycap_links VALUES (?,?)', [id, caps[0]]);
    }
    db.run('DELETE FROM mounts WHERE board=?', [id]);
    for (const [part, qty] of Object.entries(source.mounted ?? old?.mounted ?? {})) {
      if (!['Switch', 'Accessory'].includes(before.get(Number(part))?.category) || !validCount(qty)) {
        throw new Error('장착 대상과 수량을 확인하세요.');
      }
      db.run('INSERT INTO mounts VALUES (?,?,?)', [id, Number(part), qty]);
    }
  }
  if (starting) {
    const linked=inventory(db)
    record(db,linked,id)
    const current=linked.get(id)
    delete item.pending_switch_id
    item.disposal_parts=[...Object.entries(current.mounted).map(([part,n])=>[+part,n]),...current.cap_links.map(part=>[part,1])]
    changeStock(db,before,item.disposal_parts,-1)
    db.run('DELETE FROM mounts WHERE board=?',[id])
    db.run('DELETE FROM keycap_links WHERE board=?',[id])
    db.run('UPDATE items SET info=? WHERE id=?',[JSON.stringify(item),id])
  }
  const after = inventory(db);
  if (board && old?.disposal_price != null && item.disposal_price == null) migrateSwitchNames(db,after)
  for (const b of affected) record(db, after, b);
  return id;
}

// 검증된 파일의 ID만 새 DB ID로 변환한다. 기존 품목을 연결하거나 갱신하지 않는다.
function importSheet(db, plan, includeDuplicates) {
  if (plan.errors.length) throw new Error('오류가 있는 파일은 등록할 수 없습니다.')
  const added = plan.rows.filter(row => !row.skip || includeDuplicates)
  const ids = new Map()
  db.run('BEGIN')
  for (const row of added) {
    if (ids.has(row.key)) throw new Error('파일 내 ID가 중복됩니다.')
    const item = info(row.item)
    db.run('INSERT INTO items(info,photo) VALUES(?,?)', [JSON.stringify(item), row.photo ?? null])
    const id = rows(db, 'SELECT last_insert_rowid()')[0][0]
    ids.set(row.key, {id, category:item.category})
    if (item.subgroup) {
      db.run('INSERT OR IGNORE INTO subgroups VALUES (?,?)', [JSON.stringify(item.category), item.subgroup])
    }
  }
  for (const row of added) {
    const board = ids.get(row.key).id
    for (const [key,qty] of row.links) {
      const part = ids.get(key)
      if (!part) throw new Error('장착할 부품을 찾을 수 없습니다.')
      if (part.category === 'Keycaps') db.run('INSERT INTO keycap_links VALUES (?,?)', [board,part.id])
      else db.run('INSERT INTO mounts VALUES (?,?,?)', [board,part.id,qty])
    }
  }
  const current = inventory(db)
  migrateSwitchNames(db,current)
  for (const row of added) {
    if (row.item.category !== 'Keyboard') continue
    const board = ids.get(row.key).id
    if (!row.history.length) record(db, current, board)
    for (const [date,summary] of [...row.history].reverse()) {
      db.run("INSERT INTO build_history(board,saved_at,summary) VALUES (?,datetime(?,'utc'),?)",
        [board,date,summary])
    }
  }
  db.run('COMMIT')
  return added.length
}

export async function openCollection(SQL, schema) {
  const storage = await openStorage();
  storage.onversionchange = () => storage.close();
  let { bytes, revision } = await snapshot(storage);
  let db = new SQL.Database();
  db.run(schema);
  const expected = definitions(db);

  function readFile(file) {
    let staged;
    try {
      if (!(file instanceof Uint8Array) || !file.length) throw new Error(invalid);
      staged = new SQL.Database(file);
      verify(staged, expected);
      staged.run(schema);
      const migrated = migrateSwitchNames(staged,inventory(staged))
      return { staged, migrated };
    } catch {
      staged?.close();
      throw new Error(invalid);
    }
  }
  if (bytes) {
    db.close();
    try {
      const loaded = readFile(bytes)
      db = loaded.staged
      if (loaded.migrated) {
        await snapshot(storage,db.export(),revision)
        revision++
      }
    } catch (error) {
      storage.close();
      throw error;
    }
  }
  bytes = db.export();

  // 원본을 직접 편집하지 않는다. 검증과 영구 저장이 끝나야 화면에도 새 사본을 노출한다.
  async function commit(edit, file) {
    const base = revision;
    const next = edit ? new SQL.Database(bytes) : readFile(file).staged;
    try {
      next.run('PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON;');
      const result = edit?.(next);
      const updated = next.export();
      await snapshot(storage, updated, base);
      db.close();
      db = next;
      bytes = updated;
      revision = base + 1;
      return result;
    } catch (error) {
      next.close();
      throw error;
    }
  }

  return {
    items: () => [...inventory(db).values()],
    groups: category => rows(db, 'SELECT name FROM subgroups WHERE category=? ORDER BY name', [JSON.stringify(category)]).flat(),
    cover: id => rows(db, 'SELECT photo FROM items WHERE id=?', [id])[0]?.[0],
    photos: id => [
      ...rows(db, 'SELECT photo FROM items WHERE id=? AND photo IS NOT NULL', [id]),
      ...rows(db, 'SELECT photo FROM gallery WHERE board=? ORDER BY rowid', [id]),
    ].flat(),
    history: id => rows(db, "SELECT datetime(saved_at,'localtime'),summary FROM build_history WHERE board=? ORDER BY id DESC", [id])
      .map(([saved_at, summary]) => ({ saved_at, summary })),
    save: (item, photos) => commit(next => saveItem(next, item, photos)),
    importSheet: (plan, includeDuplicates = false) => commit(next => importSheet(next, plan, includeDuplicates)),
    remove: id => commit(next => {
      const all = inventory(next)
      if ([...all.values()].some(i=>i.disposal_parts?.some(([part])=>part===id))) {
        throw new Error('처분 취소에 필요한 부품은 삭제할 수 없습니다.')
      }
      const item = all.get(id);
      if (!item) throw new Error('이미 삭제된 품목입니다.');
      if (item.pending_boards.length) throw new Error('키보드에서 직접 입력한 스위치 이름을 먼저 지워 주세요.')
      if (Object.keys(item.mounted).length || item.cap_links.length) {
        throw new Error('키보드에서 연결된 키캡과 부품을 해제하고 저장한 뒤 삭제하세요.');
      }
      next.run('DELETE FROM items WHERE id=?', [id]);
    }),
    replace: file => commit(null, file),
    exportBytes: () => bytes.slice(),
    close() { db.close(); storage.close(); },
  };
}
