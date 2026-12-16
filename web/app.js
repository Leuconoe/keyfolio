import { openCollection } from './db.js'
import { categories, money, escapeHTML as esc } from './shared.js'
import { reportIssue } from './report.js'
import { edit } from './editor.js'
import { filterSpec, specKeywords } from './search.js'

const $ = selector => document.querySelector(selector)
const dialog = $('dialog')
const search = $('#search')
const specFilter = $('#spec-filter')
const disposal = $('#disposal')
const group = $('#group')
const view = $('#view')
const byId = new Map()
const urls = new Set()
const galleryUrls = new Set()
function clearGallery() {
  galleryUrls.forEach(url => URL.revokeObjectURL(url))
  galleryUrls.clear()
}
dialog.addEventListener('close', () => { if (!dialog.open) clearGallery() })
let db, items, page, category, toastTimer
const totalsKey = 'keyfolio-hide-purchase-totals'
let hidePurchaseTotals = false

const pair = (label, value) => value ? `<dt>${esc(label)}</dt><dd>${esc(value)}</dd>` : ''
const name = item => [item.maker, item.name].filter(Boolean).join(' ')
const price = item => item.price == null ? '' : money(item.price) + ' ' + item.currency
const links = item => [
  ...Object.entries(item.mounted).map(([id, qty]) => [byId.get(+id), qty]),
  ...item.cap_links.map(id => [byId.get(id), 1]),
]
const pendingLinks = item => (item.pending_switch_id ? [item.pending_switch_id] : item.pending_boards)
  .map(id => byId.get(id)).filter(Boolean)
const used = item => item.category === 'Keycaps' ? item.cap_links.length :
  Object.values(item.mounted).reduce((a,b) => a+b, 0)
const stock = item => ['Switch','Keycaps','Accessory'].includes(item.category)
function inventory(item) {
  if (!stock(item)) return item.quantity + (item.category === 'Keyboard' ? '대' : '개')
  return `잔여 ${item.quantity - used(item)} / ${item.quantity}개`
}
function modes(item) {
  if (!item.modes) return ''
  return item.modes.every(Boolean) ? '트라이모드' :
    ['유선', '2.4G 동글', '블루투스'].filter((_, i) => item.modes[i]).join(', ')
}
function specs(item) {
  const [a,b] = {
    Keyboard: ['배열', '하우징'], Switch: ['타입 / 윤활', '작동압 (gf)'],
    Keycaps: ['프로파일', '재질'], Accessory: ['종류', '규격 / 색상'], Artisan: ['디자인 이름', '색상 조합'],
  }[item.category]
  return [[a,item.spec],[b,item.variant],['바닥압 (gf)',item.bottom_out],
    ['색상',item.color],['결합 방식',item.mount],['보강판',item.plate],['튜닝',item.tuning],
    ['연결 모드',modes(item)],['키캡',item.keycaps],['스위치',item.switch_name],...item.extra]
}
function notify(text) {
  $('#toast').textContent = text
  $('#toast').hidden = false
  clearTimeout(toastTimer)
  toastTimer = setTimeout(() => $('#toast').hidden = true, 3200)
}

function refresh() {
  items = db.items().sort((a,b) => b.id-a.id)
  byId.clear()
  for (const item of items) byId.set(item.id, item)
  $('#count').textContent = `전체 ${items.length}개 품목`
  $('.cards').innerHTML = Object.entries(categories).map(([key,label]) =>
    `<li><a href="#list/${key}"><h3>${label}</h3><p>${items.filter(i => i.category === key).length}개 품목</p></a></li>`
  ).join('')
  if (page !== 'home') updateGroups()
}
function updateGroups() {
  const spec = specFilter.value
  const choices = [...new Set(items.filter(i=>i.category===category).map(filterSpec).filter(Boolean))].sort()
  const label = category==='Keyboard' ? '모든 배열' : '모든 스위치 타입'
  specFilter.replaceChildren(new Option(label,''), ...choices.map(value=>new Option(value,value)))
  specFilter.hidden = !choices.length
  if (choices.includes(spec)) specFilter.value = spec
  const current = group.value
  const groups = category ? db.groups(category) : []
  group.replaceChildren(new Option('모든 하위 분류', ''), ...groups.map(s => new Option(s, s)))
  group.hidden = groups.length === 0
  if (groups.includes(current)) group.value = current
  render()
}
function toggleFilters(open) {
  $('#filter-toggle').setAttribute('aria-expanded', String(open))
}
function route() {
  if (!db) return
  const [dest,key] = location.hash.slice(1).split('/')
  const next = ['list','purchases'].includes(dest) ? dest : 'home'
  if (next !== page) search.value = disposal.value = ''
  group.value = specFilter.value = ''
  page = next
  category = page === 'list' && Object.hasOwn(categories, key) ? key : ''
  for (const a of document.querySelectorAll('nav a')) {
    if (a.hash === '#' + page) a.setAttribute('aria-current', 'page')
    else a.removeAttribute('aria-current')
  }
  $('#home').hidden = page !== 'home'
  $('#collection').hidden = page === 'home'
  $('#collection h2').textContent = page === 'purchases' ? '구매 내역' : '내 컬렉션'
  $('#filters').hidden = page !== 'list'
  $('#filters').value = category
  $('#filters').dataset.current = category
  toggleFilters(false)
  if (page !== 'home') updateGroups()
  else clearPhotos()
  window.scrollTo({top:0,behavior:'instant'})
}
function clearPhotos() {
  urls.forEach(url => URL.revokeObjectURL(url))
  urls.clear()
}
function photo(bytes, pool) {
  const url = URL.createObjectURL(new Blob([bytes]))
  pool.add(url)
  return url
}
const thumbnails = new IntersectionObserver(entries => {
  for (const {target,isIntersecting} of entries) {
    if (!isIntersecting || !target.isConnected) continue
    thumbnails.unobserve(target)
    const bytes = db.cover(+target.dataset.photo)
    if (bytes) target.src = photo(bytes, urls)
  }
})

function render() {
  const terms = search.value.toLowerCase().trim().split(/\s+/)
  const purchasing = page === 'purchases'
  const active = [category,disposal.value,specFilter.value,group.value].filter(Boolean).length
  $('#filter-toggle').classList.toggle('active',active>0)
  $('#filter-toggle').textContent = active ? '필터 · '+active : '필터'
  const found = items.filter(item => {
    if ((category && item.category !== category) || (purchasing && item.price == null && item.disposal_price == null && !item.purchase_date) ||
        (disposal.value && (disposal.value === 'selling') !== (item.disposal_price != null)) ||
        (group.value && item.subgroup !== group.value) ||
        (specFilter.value && filterSpec(item) !== specFilter.value)) return false
    if (!terms[0]) return true
    const words = [categories[item.category], ...Object.values(item), ...specs(item).flat(),
      specKeywords(item), ...links(item).flatMap(([other]) => [name(other),specKeywords(other)]), ...pendingLinks(item).map(name)].join(' ').toLowerCase()
    return terms.every(word => words.includes(word))
  })
  let summary = `${found.length}개 품목`
  if (purchasing) found.sort((a,b) => b.purchase_date.localeCompare(a.purchase_date))
  if (purchasing && !hidePurchaseTotals) {
    const totals = new Map()
    for (const {currency,price,disposal_price} of found) {
      if (price != null) totals.set(currency, (totals.get(currency) ?? 0n) + (disposal_price==null ? BigInt(price) : 0n))
    }
    if (totals.size) summary += '  ·  보유 품목 구매가 합계'
    for (const [code,total] of totals) summary += '  ·  ' + money(total) + ' ' + code
  } else if (['Switch','Accessory','Keycaps'].includes(category)) {
    const total = found.reduce((n,i) => n+i.quantity,0)
    const mounted = found.reduce((n,i) => n+used(i),0)
    summary += `  ·  총 ${total}개  ·  장착 ${mounted}개  ·  잔여 ${total-mounted}개`
  }
  $('#summary').textContent = summary
  const root = $('#results')
  thumbnails.disconnect()
  clearPhotos()
  root.className = view.value
  if (!found.length) {
    const filtered = search.value || group.value || specFilter.value || disposal.value
    root.innerHTML = `<div class="empty"><h3>${filtered ? '검색 결과가 없습니다.' :
      purchasing ? '구매 또는 처분 내역이 없습니다.' : '아직 등록한 품목이 없습니다.'}</h3>
      ${filtered ? '<button id="reset">검색 초기화</button>' :
        '<button data-add>＋ 소장품 등록</button><button data-storage>DB 가져오기</button>'}</div>`
    return
  }
  root.innerHTML = found.map(item => {
    const description = [item.spec,item.variant,...links(item).map(([part,n]) => name(part)+' × '+n)].filter(Boolean)
    return `<button class="entry${item.hasPhoto ? ' with-photo' : ''}" data-id="${item.id}">
      <span class="picture ${item.category}">${item.hasPhoto ? `<img alt="" data-photo="${item.id}">` : ''}</span>
      <span class="identity"><small>${esc([item.disposal_price != null && '처분중',(item.pending_switch_id || item.pending_boards.length>0) && '장착 수량 미입력',item.subgroup || categories[item.category],item.purchase_date].filter(Boolean).join(' · '))}</small><strong>${esc(name(item))}</strong></span>
      <span class="quantity">${inventory(item)}</span><span class="cost">${esc(price(item))}${item.disposal_price == null ? '' : '<br>처분 '+esc(money(item.disposal_price)+' '+item.disposal_currency)}</span>
      ${view.value === 'detail' ? `<span class="description">${esc(description.join(' · '))}</span>` : ''}
    </button>`
  }).join('')
  root.querySelectorAll('[data-photo]').forEach(img => thumbnails.observe(img))
}

function modal(title, content, buttons) {
  dialog.innerHTML = `<header><h2 id="dialog-title">${esc(title)}</h2><button data-close aria-label="닫기">×</button></header>
    <section>${content}</section><footer><p class="error" role="alert"></p>${buttons}</footer>`
  dialog.querySelector('[data-close]').onclick = () => dialog.close()
  dialog.showModal()
}
function detail(id) {
  const item = byId.get(id)
  const pictures = db.photos(id)
  clearGallery()
  const connected = links(item)
  for (const other of pendingLinks(item)) connected.push([other,null])
  const history = item.category === 'Keyboard' ? db.history(id) : []
  const rows = [[item.category==='Artisan'?'제작자':'제조사',item.maker],['카테고리',categories[item.category]],['하위 분류',item.subgroup],
    ['보유 수량',inventory(item)],...specs(item),['구매 금액',price(item)],['구매처',item.seller],
    ['처분 금액',item.disposal_price == null ? '' : money(item.disposal_price)+' '+item.disposal_currency+' · 처분중'],
    ['구매일자',item.purchase_date],['보관 위치',item.location],['메모',item.notes]]
  modal(item.name, `
    ${pictures.length ? `<div class="gallery">${pictures.map(bytes => `<img src="${photo(bytes,galleryUrls)}" alt="소장품 사진">`).join('')}</div>` : ''}
    <dl>${rows.map(row => pair(...row)).join('')}</dl>
    ${connected.length ? `<h3>${item.category==='Keyboard' ? '장착 부품' : '장착 키보드'}</h3><div class="row">
    ${connected.map(([other,n]) => `<button data-id="${other.id}">${esc(name(other))} ${n == null ? "· 장착 수량 미입력" : "× "+n}</button>`).join('')}</div>` : ''}
    ${history.length ? `<details><summary>빌드 변경 이력 · ${history.length}건</summary>
    ${history.map(h => `<p class="history"><small>${esc(h.saved_at)}</small>${esc(h.summary)}</p>`).join('')}</details>` : ''}`,
    '<button class="danger" id="delete">삭제</button><button class="primary" id="modify">수정</button>')
  $('#modify').onclick = () => editor(item)
  $('#delete').onclick = async () => {
    if (!confirm(`‘${item.name}’ 품목과 사진을 삭제할까요? 삭제하면 복구할 수 없습니다.`)) return
    try {
      await db.remove(id)
      dialog.close()
      refresh()
      notify('소장품을 삭제했습니다.')
    } catch (e) { $('.error').textContent = e.message }
  }
}
function editor(item) {
  clearGallery()
  dialog.close()
  dialog.replaceChildren()
  edit({dialog,db,items,item,category:item?.category || category || 'Keyboard',
    onSaved(id) {
      refresh()
      notify('이 브라우저에 저장했습니다.')
      detail(id)
    },
    onCancel() { if (item) detail(item.id) },
  })
  const title = dialog.querySelector('h2')
  if (title) title.id = 'dialog-title'
}

function importFile(snapshot) {
  dialog.close()
  const instructions = snapshot ? `
    <p>Keyfolio에서 저장한 원본 PNG를 선택하세요. 미리보기는 내 컬렉션을 변경하지 않습니다.</p>
    <input type="file" id="snapshot-file" accept=".png" aria-label="PNG 파일 선택">` : `
    <p>Keyfolio에서 내보낸 XLSX 또는 카테고리별 시트를 선택하세요. 품목마다 삽입된 사진 한 장을 가져옵니다. 기존 품목은 변경하지 않습니다.</p>
    <p><a class="template" href="./Keyfolio-template.xlsx" download>엑셀 양식 다운로드</a></p>
    <p>양식의 소장품 시트에 품목명과 분류를 입력하세요. 작성 안내 시트에서 예시를 볼 수 있습니다.</p>
    <input type="file" id="xlsx" accept=".xlsx" aria-label="XLSX 파일 선택">`
  modal(snapshot ? '스냅샷 가져오기' : 'Excel 가져오기', instructions + `
    <p id="plan-summary" role="status"></p>
    <label class="check" hidden><input type="checkbox" id="duplicates">중복 후보와 연결된 품목도 새로 추가</label>
    <div id="preview"></div>`,
    '<button id="apply-import" class="primary" disabled>확인한 품목 추가</button>')
  const input = dialog.querySelector('input[type=file]')
  const apply = $('#apply-import')
  const duplicates = $('#duplicates')
  const label = duplicates.parentElement
  const summary = $('#plan-summary')
  const preview = $('#preview')
  const error = dialog.querySelector('.error')
  let worker, plan, cover
  function clearPreview() {
    worker?.terminate()
    if (cover) URL.revokeObjectURL(cover)
    cover = plan = null
    preview.replaceChildren()
  }
  function show() {
    const added = plan.rows.filter(row => !row.skip || duplicates.checked)
    const count = added.filter(row => row.photo).length
    summary.textContent = `추가 ${added.length}건 · 제외 ${plan.rows.length-added.length}건 · 대표 사진 ${count}장 · 오류 ${plan.errors.length}건`
    label.hidden = !plan.rows.some(row => row.skip)
    apply.disabled = !added.length || !!plan.errors.length
    const lines = plan.errors.slice(0,100).map(message => '<p class="error">' + esc(message) + '</p>')
    if (snapshot && !plan.errors.length) {
      const board = plan.rows.find(row=>row.item.category==='Keyboard')
      if (board.photo) {
        cover ??= URL.createObjectURL(new Blob([board.photo],{type:'image/png'}))
        lines.push(`<img class="snapshot-cover" src="${cover}" alt="키보드 대표 사진">`)
      }
      lines.push(`<h3>${esc(name(board.item))}</h3><dl>${specs(board.item).map(entry=>pair(...entry)).join('')}</dl>`)
    }
    for (const row of plan.rows) {
      const state = row.skip && !duplicates.checked ? '제외' : '추가'
      const item = row.item
      const text = [row.source, categories[item.category], name(item) + ' × ' + item.quantity,
        price(item), item.purchase_date].filter(Boolean).join(' · ')
      lines.push(`<p><strong>${state}</strong> · ${esc(text)}</p>`)
    }
    preview.innerHTML = lines.join('')
  }
  duplicates.onchange = show
  input.onchange = () => {
    clearPreview()
    label.hidden = apply.disabled = true
    duplicates.checked = false
    error.textContent = summary.textContent = ''
    const file = input.files[0]
    if (!file) return
    if (file.size > (snapshot ? 32 : 128) * 1024 * 1024) {
      error.textContent = snapshot ? '32 MiB 이하의 PNG 파일을 선택해 주세요.' : '128 MiB 이하의 XLSX 파일을 선택해 주세요.'
      return
    }
    summary.textContent = '파일을 읽고 있습니다…'
    worker = new Worker('./import-worker.js',{type:'module'})
    worker.onmessage = ({data}) => { worker.terminate(); plan = data; show() }
    worker.onerror = () => { worker.terminate(); summary.textContent = '파일을 읽을 수 없습니다.' }
    worker.postMessage({ file, items, snapshot })
  }
  const busy = event => event.preventDefault()
  function lock(value) {
    input.disabled = duplicates.disabled = apply.disabled = dialog.querySelector('[data-close]').disabled = value
    if (value) dialog.addEventListener('cancel',busy)
    else dialog.removeEventListener('cancel',busy)
  }
  apply.onclick = async () => {
    lock(true)
    try {
      const n = await db.importSheet(plan,duplicates.checked)
      lock(false)
      dialog.close()
      refresh()
      notify(`${n}개 품목을 추가했습니다.`)
    } catch (e) { lock(false); error.textContent = e.message }
  }
  // 설정창을 닫은 직후에도 close 이벤트가 전달될 수 있다.
  const cleanup = () => {
    if (dialog.open && input.isConnected) return
    clearPreview()
    dialog.removeEventListener('close',cleanup)
  }
  dialog.addEventListener('close',cleanup)
}

function settings() {
  if (!db) return
  modal('설정', `
    <h3>구매 내역</h3>
    <label class="check"><input type="checkbox" id="hide-totals" ${hidePurchaseTotals ? 'checked' : ''}>총 금액 숨김</label>
    <p class="muted">통화별 합계만 숨깁니다. 개별 품목의 구매가는 계속 표시됩니다.</p>
    <h3>데이터 관리</h3>
    <div class="row"><button id="snapshot">스냅샷 가져오기</button><button id="excel">Excel 가져오기</button>
      <button data-storage>DB 가져오기 · 내보내기 →</button></div>
    <h3>도움말</h3>
    <div class="row"><button id="report-issue">이슈 리포트</button>
      <span class="muted">GitHub 계정 없이 문제를 신고할 수 있습니다.</span></div>
    <p><a href="../" target="_blank" rel="noopener">데스크톱 버전 안내 ↗</a> · <a href="sql.js-LICENSE.txt" target="_blank" rel="noopener">sql.js 라이선스</a></p>`,
    '<button class="primary" id="done">완료</button>')
  $('#done').onclick = () => dialog.close()
  $('#report-issue').onclick = () => reportIssue(dialog,modal,settings)
  $('#snapshot').onclick = () => importFile(true)
  $('#excel').onclick = () => importFile(false)
  $('#hide-totals').onchange = event => {
    hidePurchaseTotals = event.target.checked
    if (page === 'purchases') render()
    try {
      localStorage.setItem(totalsKey, String(hidePurchaseTotals))
    } catch {
      dialog.querySelector('.error').textContent = '설정을 저장할 수 없어 현재 탭에만 적용합니다.'
    }
  }
}
function storage() {
  if (!db) return
  dialog.close()
  modal('DB 가져오기 · 내보내기', `
    <h3>이 브라우저에 ${items.length}개 품목이 있습니다.</h3>
    <p>데이터는 이 기기의 브라우저에 저장됩니다. 다른 기기나 데스크톱 앱과 자동으로 동기화되지 않습니다.</p>
    <h3>SQLite 백업</h3>
    <p>사진과 구매 내역, 메모, 가져온 데스크톱 설정도 포함됩니다. 개인 폴더에 보관하세요.</p>
    <button id="download">DB 내보내기</button>
    <h3>백업으로 교체</h3>
    <p>데스크톱 앱을 종료한 뒤 <code>data/collection.sqlite3</code> 또는 Keyfolio 백업을 선택하세요. 기존 웹 컬렉션 전체를 교체하므로 먼저 내보내세요.</p>
    <input id="file" type="file" accept=".sqlite3,.db,.sqlite" aria-label="가져올 SQLite 파일">`,
    '<button class="primary" id="import" disabled>DB 가져오기</button>')
  $('#download').onclick = () => {
    const link = document.createElement('a')
    link.href = URL.createObjectURL(new Blob([db.exportBytes()], {type:'application/vnd.sqlite3'}))
    link.download = 'collection.sqlite3'
    link.click()
    setTimeout(() => URL.revokeObjectURL(link.href),60000)
  }
  $('#file').onchange = () => { $('#import').disabled = !$('#file').files.length }
  $('#import').onclick = async () => {
    const file = $('#file').files[0]
    if (!file || !confirm(`현재 브라우저의 컬렉션(${items.length}개 품목)을 ‘${file.name}’ 파일로 교체할까요? 기존 내용은 사라집니다.`)) return
    const button = $('#import')
    button.disabled = true
    const error = dialog.querySelector('.error')
    const busy = e => e.preventDefault()
    dialog.addEventListener('cancel',busy)
    dialog.querySelector('[data-close]').disabled = true
    try {
      await db.replace(new Uint8Array(await file.arrayBuffer()))
      dialog.close()
      search.value = group.value = specFilter.value = disposal.value = ''
      refresh()
      notify(`${items.length}개 품목을 가져왔습니다.`)
    } catch (e) { error.textContent = e.message }
    finally {
      dialog.removeEventListener('cancel',busy)
      dialog.querySelector('[data-close]').disabled = button.disabled = false
    }
  }
}
function find() {
  if (!db || dialog.open) return
  if (page !== 'list' || category) {
    location.hash = 'list'
    route()
  }
  search.focus()
  search.select()
}
async function start() {
  if (/Mac|iPhone|iPad/.test(navigator.platform)) $('#find kbd').textContent = '⌘ K'
  const response = await fetch('schema.sql')
  if (!response.ok) throw new Error('저장 형식을 읽을 수 없습니다.')
  db = await openCollection(await window.initSqlJs(), await response.text())
  refresh()
  try { hidePurchaseTotals = localStorage.getItem(totalsKey) === 'true' } catch {}
  window.addEventListener('storage', event => {
    if (event.key !== totalsKey) return
    hidePurchaseTotals = event.newValue === 'true'
    if ($('#hide-totals')) $('#hide-totals').checked = hidePurchaseTotals
    if (page === 'purchases') render()
  })
  try { view.value = localStorage.getItem('keyfolio-view') || 'thumb' } catch {}
  if (!view.value) view.value = 'thumb'
  $('#filters').replaceChildren(new Option('전체 분류',''), ...Object.entries(categories).map(([k,v])=>new Option(v,k)))
  $('#filters').onchange = event => {
    const key = event.target.value
    location.hash = key ? '#list/'+key : '#list'
  }
  const compact = matchMedia('(max-width: 600px)')
  const searchHint = search.placeholder
  const updateHint = () => { search.placeholder = compact.matches ? '소장품 검색' : searchHint }
  updateHint()
  compact.addEventListener('change',updateHint)
  const toggle = $('#filter-toggle')
  toggle.onclick = () => toggleFilters(toggle.getAttribute('aria-expanded') !== 'true')
  document.addEventListener('click', event => {
    if (!event.target.closest('.filter-picker')) toggleFilters(false)
  })
  $('.filter-picker').onkeydown = event => {
    if (event.key === 'Escape') { toggleFilters(false); toggle.focus() }
  }
  route()
  $('#main').hidden = false
  $('#loading').hidden = true
  disposal.onchange = specFilter.onchange = group.onchange = search.oninput = render
  view.onchange = () => {
    try { localStorage.setItem('keyfolio-view',view.value) } catch {}
    render()
  }
  $('#find').onclick = find
  $('#storage').onclick = settings
  window.addEventListener('hashchange',route)
  document.addEventListener('keydown',e => {
    if (dialog.open) return
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
      e.preventDefault()
      find()
    }
  })
  document.addEventListener('click',e => {
    const button = e.target.closest('button')
    if (!button) return
    if (button.hasAttribute('data-add')) editor()
    if (button.hasAttribute('data-storage')) storage()
    if (button.dataset.id) {
      dialog.close()
      detail(+button.dataset.id)
    }
    if (button.id === 'reset') { search.value = group.value = specFilter.value = disposal.value = ''; render() }
  })
}
// 지연 로드한 SQLite 스크립트가 준비된 뒤 초기화한다.
document.addEventListener('DOMContentLoaded', () => {
  start().catch(e => {
    $('#loading').textContent = '컬렉션을 열 수 없습니다. 브라우저의 사이트 저장 권한을 확인해 주세요. ' + e.message
  })
}, {once:true})
