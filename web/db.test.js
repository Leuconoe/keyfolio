import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { IDBFactory } from 'fake-indexeddb';
import initSqlJs from 'sql.js';
import { openCollection } from './db.js';

const SQL = await initSqlJs();
const schema = await readFile(new URL('../src/schema.sql', import.meta.url), 'utf8');
const open = () => openCollection(SQL, schema);
const item = (category, name, quantity = 1) => ({ category, name, quantity, currency: 'KRW' });
const board = item('Keyboard', '테스트 65');
const images = [Uint8Array.of(0xff, 0xd8, 0xff), Uint8Array.of(1, 2, 3)];

test.beforeEach(() => { globalThis.indexedDB = new IDBFactory(); });

test('직접 입력한 수량만 보유와 장착에 추가하고 저장 실패 시 함께 되돌린다', async () => {
  const db = await open()
  const bought = await db.save(item('Switch','Mint',90))
  const id = await db.save({...board,switch_name:'Mint',manual_count:67},images)
  await db.save({...board,switch_name:' mint ',manual_count:87})
  const get = id=>db.items().find(i=>i.id===id)
  const batch = db.items().find(i=>i.manual_batch)
  assert.equal(batch.quantity,154)
  assert.equal(batch.mounted[id],67)
  assert.equal(get(bought).quantity,90)
  await db.save(get(id))
  await assert.rejects(db.save({...board,switch_name:'Mint',manual_count:30,cap_links:[98765]}))
  assert.equal(get(batch.id).quantity,154)
  assert.deepEqual(db.photos(id),images)
  db.close()
})

test('기존 이름은 수량을 추정하지 않고 한 번만 연결한다', async () => {
  let db=await open()
  const old=new SQL.Database()
  old.run(schema)
  for (const name of ['Spring Rain','spring  rain']) old.run('INSERT INTO items(info) VALUES(?)',[JSON.stringify({...board,switch_name:name})])
  await db.replace(old.export())
  old.close()
  db.close()
  db=await open()
  assert.equal(db.items().length,3)
  const batch=db.items().find(i=>i.manual_batch)
  assert.equal(batch.quantity,0)
  assert.equal(batch.pending_boards.length,2)
  await assert.rejects(db.remove(batch.id),/스위치/)
  const first = db.items().find(i=>i.id===1)
  assert.equal(first.pending_switch_id,batch.id)
  await db.save({...first,manual_count:67})
  const updated = db.items().find(i=>i.id===batch.id)
  assert.deepEqual(updated.pending_boards,[2])
  assert.equal(updated.quantity,67)
  assert.equal(updated.mounted[1],67)
  db.close()
})

test('처분 확인 후 연결분만 한 번 차감하고 취소 시 재고와 장착을 함께 복구한다', async () => {
  const db=await open()
  const sw=await db.save(item('Switch','리니어',90))
  const caps=await db.save(item('Keycaps','PBT'))
  const foam=await db.save(item('Accessory','폼',2))
  const id=await db.save({...board,price:50000,mounted:{[sw]:67,[foam]:1},cap_links:[caps]})
  await db.save({...board,name:'다른 키보드',mounted:{[sw]:10}})
  const get=id=>db.items().find(i=>i.id===id)
  await assert.rejects(db.save({...get(sw),disposal_price:100}),/분리/)
  await db.save({...get(id),disposal_price:0,disposal_currency:'USD'})
  assert.equal(get(sw).quantity,23)
  assert.equal(get(caps).quantity,0)
  assert.equal(get(foam).quantity,1)
  assert.equal(get(id).price,50000)
  assert.equal(get(id).disposal_price,0)
  assert.deepEqual(get(id).mounted,{})
  assert.deepEqual(get(id).cap_links,[])
  await db.save({...get(id),disposal_price:550000})
  await db.replace(db.exportBytes())
  assert.equal(get(sw).quantity,23)
  await assert.rejects(db.remove(sw),/처분/)
  await db.save({...get(caps),disposal_price:5})
  const before=db.exportBytes()
  await assert.rejects(db.save({...get(id),disposal_price:null}),/부품/)
  assert.deepEqual(db.exportBytes(),before)
  await db.save({...get(caps),disposal_price:null})
  await db.save({...get(id),disposal_price:null})
  assert.equal(get(sw).quantity,90)
  assert.equal(get(caps).quantity,1)
  assert.equal(get(foam).quantity,2)
  assert.deepEqual(get(id).mounted,{[sw]:67,[foam]:1})
  assert.deepEqual(get(id).cap_links,[caps])
  assert.equal(db.history(id).length,3)
  db.close()
})

test('스위치 사용자 항목의 압력을 기본 칸으로 옮기고 다른 측정값은 보존한다', async () => {
  const db = await open();
  await db.save({...item('Switch','Linear'),extra:[
    ['입력압', '35±2'], ['작동압 (gf)','35±2'], ['바닥압','45'], ['바닥압 (gf)','50'], ['스프링','20mm'],
  ]});
  const [sw] = db.items();
  assert.equal(sw.variant, '35±2');
  assert.equal(sw.bottom_out, '45');
  assert.deepEqual(sw.extra, [['바닥압 (gf)','50'],['스프링','20mm']]);
  db.close();
});

test('엑셀 파일 안의 ID를 새 ID로 변환하며 등록 중 오류가 생기면 전부 취소한다', async () => {
  const db = await open();
  const original = await db.save(item('Artisan','기존 품목'));
  const plan = { errors:[], rows:[
    {key:'1',item:item('Switch','리니어',90),photo:images[0],links:[],history:[]},
    {key:'2',item:board,links:[['1',67]],history:[['2024-02-29 12:34:56','최초 구성']]},
  ]};
  assert.equal(await db.importSheet(plan),2);
  const [kb,sw,old] = db.items();
  assert.equal(old.id,original);
  assert.equal(kb.mounted[sw.id],67);
  assert.deepEqual(db.cover(sw.id),images[0]);
  assert.equal(db.history(kb.id)[0].summary,'최초 구성');
  const before = db.exportBytes();
  plan.rows[1].links[0][1] = 91;
  await assert.rejects(db.importSheet(plan), /초과/);
  assert.deepEqual(db.exportBytes(),before);
  db.close();
});

test('모든 분류에서 여러 사진을 저장하고 대표 사진을 바꿀 수 있다', async () => {
  const db = await open();
  for (const category of ['Keyboard','Switch','Keycaps','Artisan','Accessory']) {
    const draft = item(category, category);
    const id = await db.save(draft, images);
    assert.deepEqual(db.photos(id), images);
    await db.save({...draft, id}, [...images].reverse());
    assert.deepEqual(db.cover(id), images[1]);
    assert.deepEqual(db.photos(id)[1], images[0]);
    await db.remove(id);
    assert.deepEqual(db.photos(id), []);
  }
  db.close();
});

test('구매일자는 선택 사항이며 실제로 존재하는 날짜만 저장한다', async () => {
  const db = await open();
  await assert.rejects(db.save({...board, purchase_date:'2025-02-29'}), /구매일자/);
  const id = await db.save({...board, purchase_date:'2024-02-29'});
  assert.equal(db.items()[0].purchase_date, '2024-02-29');
  await db.save({...board, id, purchase_date:''});
  assert.equal(db.items()[0].purchase_date, '');
  db.close();
});

test('장착과 잔여 재고, 사진 및 변경 이력이 브라우저 재실행 후 유지된다', async () => {
  const db = await open();
  const sw = await db.save({ ...item('Switch', '리니어', 90), subgroup: '저소음', price: 123456, currency: 'CNY' });
  const caps = await db.save(item('Keycaps', '무각'));
  const foam = await db.save(item('Accessory', '폼'));
  const id = await db.save({ ...board, mounted: { [sw]: 67, [foam]: 1 }, cap_links: [caps] }, images);
  assert.equal(db.history(id).length, 1);
  await db.save({ ...db.items()[0], notes: '메모 변경' });
  assert.equal(db.history(id).length, 1);
  await db.save({ ...db.items().find(i => i.id === sw), name: '새 이름' });
  db.close();
  const copy = await open();
  const [kb, mat, keycaps, switches] = copy.items();
  assert.deepEqual(copy.groups('Switch'), ['저소음']);
  assert.deepEqual(copy.photos(id), images);
  assert.deepEqual(copy.cover(id), images[0]);
  assert.equal(kb.hasPhoto, true);
  assert.equal(switches.price, 123456);
  assert.equal(switches.quantity - switches.mounted[id], 23);
  assert.equal(mat.mounted[id], 1);
  assert.deepEqual(keycaps.cap_links, [id]);
  assert.deepEqual(kb.cap_links, [caps]);
  assert.equal(copy.history(id).length, 2);
  assert.match(copy.history(id)[0].summary, /스위치 새 이름 \(#1\) × 67개/);
  assert.match(copy.history(id)[1].summary, /스위치 리니어/);
  await copy.save({ ...kb, mounted: {}, cap_links: [] }, []);
  assert.equal(copy.items()[0].hasPhoto, false);
  assert.deepEqual(copy.photos(id), []);
  await copy.remove(sw);
  await copy.remove(id);
  assert.deepEqual(copy.history(id), []);
  assert.deepEqual(copy.groups('Switch'), ['저소음']);
  copy.close();
});

test('과다 장착, 수량 축소, 연결 중 삭제, 정밀도 손실은 모두 원본을 보존한다', async () => {
  const db = await open();
  const sw = await db.save(item('Switch', '스위치', 90));
  const caps = await db.save(item('Keycaps', '키캡'));
  const id = await db.save({ ...board, mounted: { [sw]: 67 }, cap_links: [caps] });
  const before = db.exportBytes();
  await assert.rejects(db.save({ ...board, mounted: { [sw]: 24 } }), /초과/);
  await assert.rejects(db.save({ ...board, cap_links: [caps] }), /초과/);
  await assert.rejects(db.save({ ...db.items().at(-1), quantity: 66 }), /초과/);
  await assert.rejects(db.save({ ...board, price: 2 ** 53 }), /금액/);
  await assert.rejects(db.save({ ...board, currency: '원' }), /통화/);
  for (const linked of [id, sw, caps]) await assert.rejects(db.remove(linked), /해제/);
  assert.deepEqual(db.exportBytes(), before);
  db.close();
});

test('데스크톱 SQLite 가져오기, 편집 후 다시 내보내기에서 설정과 사진을 유지한다', async () => {
  const desktop = new SQL.Database();
  desktop.run(schema);
  desktop.run('INSERT INTO items(info,photo) VALUES(?,?)', [JSON.stringify(board), images[0]]);
  desktop.run('INSERT INTO preferences VALUES(?,?)', ['ui', '{"currency":"USD"}']);
  const db = await open();
  await db.replace(desktop.export());
  desktop.close();
  await db.save({ ...db.items()[0], color: '흰색' });
  const exported = new SQL.Database(db.exportBytes());
  assert.equal(exported.exec('PRAGMA integrity_check')[0].values[0][0], 'ok');
  assert.deepEqual(exported.exec('PRAGMA foreign_key_check'), []);
  assert.equal(exported.exec('SELECT value FROM preferences')[0].values[0][0], '{"currency":"USD"}');
  const [[json, image]] = exported.exec('SELECT info,photo FROM items')[0].values;
  const data = JSON.parse(json);
  assert.equal(data.color, '흰색');
  for (const key of ['id', 'hasPhoto', 'mounted', 'cap_links']) assert.ok(!(key in data));
  assert.deepEqual(image, images[0]);
  exported.close();
  db.close();
});

test('외부 DB, 손상된 파일, 추가 테이블과 트리거, 유효하지 않은 품목은 복원하지 않는다', async () => {
  const db = await open();
  await db.save(board);
  const before = db.exportBytes();
  await assert.rejects(db.replace(Uint8Array.of(9, 4)));
  for (const sql of [
    'CREATE TABLE unrelated(id)',
    schema + 'CREATE TABLE extra(id)',
    schema + 'CREATE TRIGGER extra AFTER INSERT ON items BEGIN SELECT 1; END;',
    schema + "INSERT INTO items(info) VALUES('{}')",
  ]) {
    const other = new SQL.Database();
    other.run(sql);
    await assert.rejects(db.replace(other.export()), /백업/);
    other.close();
  }
  assert.deepEqual(db.exportBytes(), before);
  db.close();
});

test('다른 탭에서 뒤늦게 저장해도 최근 변경이 보존된다', async () => {
  const [first, second] = await Promise.all([open(), open()]);
  const original = second.exportBytes();
  await first.save(board);
  await assert.rejects(second.save(item('Artisan', '고양이')), /새로고침/);
  await assert.rejects(second.replace(original), /새로고침/);
  const reopened = await open();
  assert.deepEqual(reopened.items(), first.items());
  assert.deepEqual(second.items(), []);
  for (const db of [first, second, reopened]) db.close();
});
