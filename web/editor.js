import { categories, escapeHTML as esc, money } from './shared.js'
import { filterSpec, specKeywords } from './search.js'
import { mounts, tuning, plates } from './options.js'

const fields = {
  Keyboard: ['배열', '하우징'],
  Switch: ['타입 / 윤활', '작동압 (gf)'],
  Keycaps: ['프로파일', '재질'],
  Artisan: ['디자인 이름', '색상 조합'],
  Accessory: ['종류', '규격 / 색상'],
}
const modes = ['유선', '2.4G 동글', '블루투스']
const currencies = ['KRW', 'USD', 'CNY', 'JPY', 'EUR', 'GBP', 'TWD', 'HKD']

function priceUnits(text) {
  if (!text) return null
  if (!/^(?:\d+|\d{1,3}(?:,\d{3})+)(?:\.\d{0,4})?$/.test(text))
    throw new Error('금액은 0 이상, 소수점 아래 네 자리까지 입력해 주세요.')
  const [whole, fraction = ''] = text.replaceAll(',', '').split('.')
  const amount = Number(whole + fraction.padEnd(4, '0'))
  if (!Number.isSafeInteger(amount)) throw new Error('금액이 너무 큽니다.')
  return amount
}

function wirePrice(input) {
  let grouped = false
  input.onbeforeinput = () => {
    grouped = input.value.includes(',') && /^\d{1,3}(?:,\d{3})+(?:\.\d{0,4})?$/.test(input.value)
  }
  input.oninput = event => {
    if (event.isComposing) return
    const raw = input.value
    const text = raw.trim()
    // 잘못된 쉼표가 포함된 금액을 붙여넣으면 저장 시 기존 검증 오류를 표시한다.
    const regroup = grouped && !event.data?.includes(',') &&
      !(event.inputType === 'insertFromPaste' && event.data == null)
    const [whole] = text.split('.')
    const digits = whole.replaceAll(',', '')
    const suffix = text.slice(whole.length)
    try { priceUnits(regroup ? digits + suffix : text) } catch { return }
    const formatted = digits.replace(/\B(?=(\d{3})+(?!\d))/g, ',') + suffix
    if (raw === formatted) return
    const count = raw.slice(0, input.selectionStart).replace(/[^\d.]/g, '').length
    let caret = 0
    for (let n = 0; n < count && caret < formatted.length; caret++) {
      if (formatted[caret] !== ',') n++
    }
    input.value = formatted
    input.setSelectionRange(caret, caret)
  }
}

const keylabFields = {
  'Tactile Force': '택타일 압력', 'Pre-travel': '입력 지점', 'Total Travel': '총 이동 거리',
  'Stem Material': '스템 재질', 'Top Housing Material': '상부 하우징 재질',
  'Bottom Housing Material': '하부 하우징 재질', 'Factory Lubed': '공장 윤활',
  Spring: '스프링', 'LED Support': 'LED 지원', Designer: '디자이너', Profile: '프로파일',
  Silent: '저소음', 'Pin Count': '핀 수', 'Sensing Type': '감지 방식', 'Rapid Trigger': '래피드 트리거',
}

// src/switch_import.rs와 같은 영문 상세 페이지의 일반 텍스트만 읽는다.
function parseSwitch(text) {
  if (text.length > 3 * 1024 * 1024) return null
  const lines = text.split(/[\r\n\t]/).map(s => s.trim()).filter(Boolean)
  const start = lines.findIndex(s => ['Specifications', 'Physical Specifications', 'Profile Information'].includes(s))
  if (start < 1) return null
  const heading = lines.slice(0, start)
  let index = heading.findIndex(s => /^(Standard|Low) Profile/.test(s)) - 1
  if (index < 0) {
    const next = heading.findLastIndex(s => s.endsWith('Next'))
    if (next < 0) return null
    index = next + 2
  }
  const name = heading[index]
  const maker = heading[index - 1] || ''
  if (!name || name.length > 240 || maker.length > 160) return null
  const end = lines.findIndex((s, i) => i > start && ['Vendor Information', 'Featured in blog', 'Related Switches', 'Reviews'].includes(s))
  const specs = lines.slice(start, end < 0 ? undefined : end)
  function field(key) {
    const i = specs.findIndex(s => s.toLowerCase() === key.toLowerCase())
    const value = i >= 0 && specs[i + 1]
    return value && value.length < 256 && !['-', '—', 'N/A'].includes(value) ? value : ''
  }
  const spec = field('Type')
  const variant = field('Actuation Force').replace(/\s*gf?$/i, '')
  const bottom_out = field('Bottom Out Force').replace(/\s*gf?$/i, '')
  if (!spec && !variant && !bottom_out) return null
  const extra = Object.entries(keylabFields).map(([key, label]) => [label, field(key)]).filter(([, v]) => v)
  return { name, maker: maker.endsWith('Next') ? '' : maker, spec, subgroup: spec, variant, bottom_out, extra }
}

export async function compress(file, edge=1280) {
  const bitmap = await createImageBitmap(file)
  const canvas = document.createElement('canvas')
  try {
    const scale = Math.min(1, edge / Math.max(bitmap.width, bitmap.height))
    canvas.width = Math.max(1, Math.round(bitmap.width * scale))
    canvas.height = Math.max(1, Math.round(bitmap.height * scale))
    canvas.getContext('2d').drawImage(bitmap, 0, 0, canvas.width, canvas.height)
  } finally {
    bitmap.close()
  }
  const blob = await new Promise(resolve => canvas.toBlob(resolve, 'image/png'))
  return new Uint8Array(await blob.arrayBuffer())
}

function partList(items, item) {
  if (item.disposal_price!=null) return '<p>처분을 취소한 뒤 장착할 수 있습니다.</p>'
  const parts = items.filter(x => x.disposal_price==null && x.quantity>0 && ['Switch', 'Accessory', 'Keycaps'].includes(x.category))
  if (!parts.length) return '<p class="muted">스위치, 키캡 세트, 액세서리를 먼저 등록하면 여기에서 연결할 수 있습니다.</p>'
  const rows = parts.map(part => {
    const caps = part.category === 'Keycaps'
    const qty = item?.mounted?.[part.id] || 0
    const linked = caps ? item?.cap_links?.includes(part.id) : qty > 0
    const used = caps ? part.cap_links.length : Object.values(part.mounted).reduce((n, v) => n + v, 0)
    const max = part.quantity - used + (caps ? Number(!!linked) : qty)
    const name = esc([part.maker, part.name].filter(Boolean).join(' '))
    return `<div class="part" data-search="${esc(specKeywords(part))}">
      <label class="check"><input type="checkbox" name="${caps ? 'caps' : 'part'}" value="${part.id}"
        ${part.category === 'Switch' ? 'data-switch' : ''}
        ${linked ? 'checked' : ''} ${max < 1 ? 'disabled' : ''}>
        <span>${name} <small class="muted">${categories[part.category]} ${esc(filterSpec(part))} · #${part.id} · 최대 ${max}개</small></span>
      </label>
      ${caps ? '' : `<input aria-label="${name} 장착 수량" type="number" name="qty-${part.id}" min="1" max="${max}" value="${qty || 1}" required ${linked ? '' : 'disabled'}>`}
    </div>`
  })
  return `<input type="search" name="filter" aria-label="부품 검색" placeholder="이름, 제조사, 타입으로 부품 검색">
    ${rows.join('')}<p class="muted" id="no-parts" hidden>검색 결과가 없습니다.</p>`
}

function formBody(category, data, items) {
  const board = category === 'Keyboard'
  const sw = category === 'Switch'
  const same = items.filter(x => x.category === category)
  const [spec, variant] = fields[category]
  function field(key, label, choices = [], attributes = '') {
    const options = [...new Set([...choices, ...same.map(x => x[key])].filter(Boolean))]
    const amount = key==='price' || key==='disposal_price'
    const value = amount && data[key]!=null ? money(data[key]) : data[key] ?? ''
    if (options.length) {
      return `<div class="choice">
        <label for="field-${key}">${label}</label>
        <input id="field-${key}" name="${key}" value="${esc(value)}" ${attributes}>
        <div id="options-${key}" role="listbox" hidden>${options.map(v=>`<div role="option">${esc(amount ? money(v) : v)}</div>`).join('')}</div>
      </div>`
    }
    return `<label>${label}<input name="${key}" value="${esc(value)}" ${attributes}></label>`
  }
  function currency(key,label) {
    const code = data[key] || data.currency || 'KRW'
    const options = [...new Set([...currencies,...items.map(i=>i[key]),code].filter(Boolean))]
    return `<div class="currency"><label>${label}<select name="${key}">
      ${options.map(c=>`<option ${c === code ? 'selected' : ''}>${esc(c)}</option>`).join('')}
      <option value="">직접 입력</option>
    </select></label>
    <input name="${key}_custom" aria-label="${label} 직접 입력" placeholder="CAD" maxlength="3" pattern="[a-zA-Z]{3}" title="영문 세 글자" disabled hidden required></div>`
  }
  return `<div class="fields basics">
    <label>카테고리<select name="category" ${data.id ? 'disabled' : ''}>
      ${Object.entries(categories).map(([key, name]) =>
        `<option value="${key}" ${key === category ? 'selected' : ''}>${name}</option>`).join('')}
    </select></label>
    <div class="choice subgroup">
      <label for="subgroup">하위 카테고리</label>
      <input id="subgroup" name="subgroup" value="${esc(data.subgroup ?? '')}" placeholder="입력 또는 선택">
    </div>
    ${field('name', '품목명 *', [], 'required autofocus')}
    ${field('maker', category === 'Artisan' ? '제작자' : '제조사')}
    ${category === 'Keycaps' ? `<details class="sets" ${data.quantity > 1 ? 'open' : ''}>
      <summary>보유 수량 <span>${Number(data.quantity)}세트</span></summary>
      ${field('quantity','세트 수', [], 'type="number" min="0" max="999999" required')}
    </details>` : !board ? field('quantity', '보유 수량', [], `type="number" min="${category==='Artisan'?1:0}" max="999999" required`) :
      '<label class="check wide"><input type="checkbox" name="custom" ' + (data.custom ? 'checked' : '') + '>커스텀 키보드</label>'}
    ${field('location', category === 'Artisan' ? '보관함 / 장착 위치' : '보관 위치')}
  </div>
  <div class="photo-heading"><h3>사진</h3>
    <button type="button" class="paste-photo">사진 붙여넣기 <kbd>Ctrl+V</kbd></button>
  </div>
  <div class="photo-rail">
    <label class="photo-add" aria-label="사진 추가" title="여러 장 선택 또는 끌어 놓기">
      <input type="file" name="files" aria-label="사진 선택" accept="image/jpeg,image/png,image/webp" multiple>
      <span aria-hidden="true">+</span>
    </label>
    <div class="photos"></div>
  </div>
  ${sw ? `<div class="keylab-paste">
    <label for="keylab">KeyLab DB</label>
    <textarea rows="1" id="keylab" name="keylab" aria-label="KeyLab DB 본문" placeholder="영문 상세 페이지 전체 붙여넣기"></textarea>
    <span class="muted" role="status" id="import-status"></span>
  </div>` : ''}
  <h3>상세 사양</h3>
  <div class="fields">
    ${field('spec', spec)}
    ${sw ? '' : field('variant', variant)}
    ${board ? `
      ${field('color', '색상')}
      ${field('mount', '결합 방식', mounts)}
      ${field('plate', '보강판', plates)}
      ${field('tuning', '폼 및 하우징 튜닝', tuning)}
      <div class="wide row">연결 모드
        <label class="check"><input name="tri" type="checkbox">트라이모드</label>
        ${modes.map((label, i) => `<label class="check"><input type="checkbox" name="mode" ${data.modes?.[i] ? 'checked' : ''}>${label}</label>`).join('')}
      </div>` : ''}
  </div>
  ${sw ? `<h3 id="custom-heading">사용자 항목</h3>
    <div class="fields pressures" role="group" aria-labelledby="custom-heading">
      ${field('variant', variant)}
      ${field('bottom_out', '바닥압 (gf)')}
    </div>` : ''}
  <div id="extras"></div>
  <button type="button" id="add-field">+ 사용자 항목 추가</button>
  ${board ? `<h3>장착 부품</h3>
    <div class="fields">
      ${field('switch_name', '스위치 직접 입력',items.filter(i=>i.category==='Switch').map(i=>i.name))}
      <label hidden>장착 수량<input name="manual_count" type="number" min="1" max="999999" placeholder="예시 67">
        <small>스위치 보유·장착 수량에 함께 반영됩니다.</small></label>
      ${field('keycaps', '키캡 직접 입력')}
    </div>
    <p class="muted">등록된 부품을 연결하면 해당 부품의 이름을 사용하고 재고에서 차감합니다.</p>
    ${partList(items, data)}
  ` : ''}
  <h3>구매 정보</h3>
  <div class="fields">
    <div class="money-row wide">
      ${field('price', '총 구매가', [], 'inputmode="decimal" placeholder="선택 사항"')}
      ${currency('currency','통화')}
    </div>
    ${field('seller', '구매처')}
    <label>구매일자<input type="date" name="purchase_date" value="${esc(data.purchase_date)}" min="0001-01-01" max="9999-12-31"></label>
    <div class="money-row wide">
      ${field('disposal_price','처분 금액',[],'inputmode="decimal" placeholder="입력하면 처분중으로 표시"')}
      ${currency('disposal_currency','처분 통화')}
    </div>
    <label class="wide">메모<textarea name="notes" rows="3">${esc(data.notes ?? '')}</textarea></label>
  </div>`
}

function wireChoice(box) {
  const input = box.querySelector('input')
  const menu = box.querySelector('[role=listbox]')
  const choices = Array.from(menu.children, el=>el.textContent)
  const normalize = input.inputMode === 'decimal'
    ? value=>value.replaceAll(',','')
    : value=>value.toLowerCase()
  const label = box.querySelector('label').textContent
  menu.setAttribute('aria-label',label)
  const toggle = document.createElement('button')
  toggle.type = 'button'
  toggle.setAttribute('aria-label',label+' 목록')
  toggle.setAttribute('aria-controls',menu.id)
  toggle.tabIndex = -1
  box.append(toggle)
  input.setAttribute('role','combobox')
  input.setAttribute('aria-controls',menu.id)
  input.setAttribute('aria-autocomplete','list')
  let active = -1
  function show(open, search = '') {
    active = -1
    input.removeAttribute('aria-activedescendant')
    const query = normalize(search.trim())
    const options = open ? choices.filter(s => normalize(s).includes(query)) : []
    menu.innerHTML = options.map((s,i) => `<div role="option" id="${menu.id}-${i}">${esc(s)}</div>`).join('')
    menu.hidden = !options.length
    for (const el of [input,toggle]) el.setAttribute('aria-expanded',String(!menu.hidden))
    if (!menu.hidden) {
      const bounds = input.closest('section').getBoundingClientRect()
      const rect = input.getBoundingClientRect()
      const below = bounds.bottom - rect.bottom
      menu.classList.toggle('above',below < menu.offsetHeight+8 && rect.top-bounds.top > below)
      menu.scrollTop = 0
      menu.scrollIntoView({block:'nearest'})
    }
  }
  function pick(option) {
    input.value = option.textContent
    input.focus({preventScroll:true})
    input.dispatchEvent(new Event('change',{bubbles:true}))
    show(false)
  }
  show(false)
  toggle.onmousedown = e => e.preventDefault()
  toggle.onclick = () => {
    if (input.disabled) return
    input.focus({preventScroll:true})
    show(menu.hidden)
  }
  input.onclick = () => show(true)
  input.addEventListener('input',()=>show(true,input.value))
  menu.onmousedown = e => e.preventDefault()
  menu.onclick = e => { if (e.target.matches('[role=option]')) pick(e.target) }
  box.onfocusout = e => { if (!box.contains(e.relatedTarget)) show(false) }
  input.onkeydown = e => {
    if (e.isComposing) return
    if (e.key === 'Escape' && !menu.hidden) {
      e.preventDefault()
      show(false)
    } else if (e.key === 'Enter' && active >= 0) {
      e.preventDefault()
      pick(menu.children[active])
    } else if (['ArrowDown','ArrowUp'].includes(e.key)) {
      e.preventDefault()
      if (menu.hidden) show(true)
      const count = menu.children.length
      if (!count) return
      active = e.key === 'ArrowDown' ? (active+1)%count : (active <= 0 ? count : active)-1
      for (const option of menu.children) option.setAttribute('aria-selected',String(option === menu.children[active]))
      input.setAttribute('aria-activedescendant',menu.children[active].id)
      menu.children[active].scrollIntoView({block:'nearest'})
    }
  }
}

function wireBoard(form,data) {
  const el = form.elements
  const all = selector => Array.from(form.querySelectorAll(selector))
  const modeInputs = all('[name=mode]')
  const sync = () => {
    el.tri.checked = modeInputs.every(x => x.checked)
    el.keycaps.disabled = !!form.querySelector('[name=caps]:checked')
    el.switch_name.disabled = !!form.querySelector('[name=part]:checked[data-switch]') || data.disposal_price!=null
    const typed = !el.switch_name.disabled && el.switch_name.value.trim()
    el.manual_count.disabled = el.manual_count.parentElement.hidden = !typed
    el.manual_count.required = !!typed && (!data.pending_switch_id || typed !== data.switch_name)
    el.manual_count.placeholder = el.manual_count.required ? '예시 67' : '장착 수량 미입력'
  }
  el.switch_name.oninput = el.switch_name.onchange = sync
  el.tri.onchange = () => modeInputs.forEach(x => { x.checked = el.tri.checked })
  modeInputs.forEach(x => { x.onchange = sync })
  const sets = all('[name=caps]')
  for (const check of sets) {
    check.onchange = () => {
      for (const other of sets) if (other !== check) other.checked = false
      sync()
    }
  }
  for (const check of all('[name=part]')) {
    const amount = el[`qty-${check.value}`]
    check.onchange = () => {
      amount.disabled = !check.checked
      sync()
    }
    amount.oninvalid = () => {
      el.filter.value = ''
      el.filter.oninput()
    }
  }
  sync()
  if (!el.filter) return
  el.filter.onkeydown = event => {
    if (event.key === 'Enter' && !event.isComposing) event.preventDefault()
  }
  el.filter.oninput = () => {
    const query = el.filter.value.trim().toLowerCase()
    const parts = all('.part')
    for (const row of parts) {
      const words = row.textContent.toLowerCase()+' '+row.dataset.search
      row.hidden = !query.split(/\s+/).every(term=>words.includes(term))
    }
    form.querySelector('#no-parts').hidden = parts.some(row => !row.hidden)
  }
}

function addField(form, key = '', value = '') {
  const row = document.createElement('div')
  row.className = 'extra'
  row.innerHTML = `<input aria-label="항목명" placeholder="항목명" value="${esc(key)}">
    <input aria-label="항목 값" placeholder="값" value="${esc(value)}">
    <button type="button" aria-label="항목 삭제">×</button>`
  row.lastElementChild.onclick = () => row.remove()
  form.querySelector('#extras').append(row)
  return row.firstElementChild
}

function currencyCode(form,key) {
  return (form.elements[key].value || form.elements[key+'_custom'].value).trim().toUpperCase()
}
function readData(form, data) {
  const text = name => form.elements[name].value.trim()
  const next = { ...data }
  for (const input of form.querySelectorAll('input[type=text],input:not([type]),textarea')) {
    if (!input.name || ['keylab', 'price', 'disposal_price'].includes(input.name)) continue
    next[input.name] = input.disabled ? '' : input.value.trim()
  }
  next.currency = currencyCode(form,'currency')
  next.price = priceUnits(text('price'))
  next.disposal_price = priceUnits(text('disposal_price'))
  next.disposal_currency = currencyCode(form,'disposal_currency') || next.currency
  next.purchase_date = text('purchase_date')
  next.quantity = data.category === 'Keyboard' ? 1 : Number(text('quantity'))
  next.extra = Array.from(form.querySelectorAll('.extra'), row =>
    Array.from(row.querySelectorAll('input'), x => x.value.trim())).filter(([k, v]) => k || v)
  if (next.extra.some(([key]) => !key)) throw new Error('사용자 항목의 이름을 입력해 주세요.')
  if (data.category === 'Keyboard') {
    if (data.disposal_price != null) next.switch_name=data.switch_name
    if (!next.switch_name || next.switch_name !== data.switch_name) delete next.pending_switch_id
    next.manual_count = form.elements.manual_count.disabled ? 0 : Number(text('manual_count'))
    next.custom = form.elements.custom.checked
    next.modes = Array.from(form.querySelectorAll('[name=mode]'), el => el.checked)
    next.cap_links = Array.from(form.querySelectorAll('[name=caps]:checked'), el => Number(el.value))
    next.mounted = Object.fromEntries(Array.from(form.querySelectorAll('[name=part]:checked'), el =>
      [el.value, Number(text(`qty-${el.value}`))]))
  }
  return next
}

function wireKeylab(form) {
  const input = form.elements.keylab
  const status = form.querySelector('#import-status')
  function fill(parsed) {
    status.textContent = ''
    if (!parsed) {
      status.textContent = '링크 대신 영문 상세 페이지의 본문 전체를 복사해 주세요.'
      return
    }
    const { extra, ...values } = parsed
    for (const [key, value] of Object.entries(values)) {
      const field = form.elements[key]
      if (!field.value.trim()) field.value = value
    }
    const rows = Array.from(form.querySelectorAll('.extra'))
    for (const [key, value] of extra) {
      const match = rows.find(row => row.firstElementChild.value.trim() === key)
      if (!match) addField(form, key, value)
      else if (!match.children[1].value.trim()) match.children[1].value = value
    }
    input.value = ''
    status.textContent = '빈칸에 사양을 채웠습니다. 사진은 이미지를 복사해 붙여넣으세요.'
  }
  input.oninput = () => {
    if (!input.value.trim()) status.textContent = ''
    else fill(parseSwitch(input.value))
  }
  // 품목명에 포커스가 있어도 제품 본문 전체를 붙여넣으면 사양을 분리한다.
  form.querySelector('section').onpaste = event => {
    const parsed = parseSwitch(event.clipboardData.getData('text/plain'))
    if (!parsed || event.target === form.elements.notes) return
    event.preventDefault()
    event.stopPropagation()
    fill(parsed)
  }
}

function confirmDisposal(old,draft,items) {
  const selling=draft.disposal_price!=null
  if (selling === (old?.disposal_price!=null)) return true
  const pairs = selling ? [
    ...Object.entries(draft.mounted??{}).map(([key,n])=>[+key,-n]),
    ...(draft.cap_links??[]).map(key=>[key,-1]),
  ] : old.disposal_parts??[]
  if (pairs.length && draft.category!=='Keyboard') throw new Error('장착 중인 부품은 먼저 키보드에서 분리해 주세요.')
  const lines = [draft.name, selling ? '처분중 · '+money(draft.disposal_price)+' '+draft.disposal_currency : '보유중']
  if (selling && draft.manual_count) lines.push(draft.switch_name+' × '+draft.manual_count+'개도 함께 처분합니다.')
  if (pairs.length) lines.push(selling ? '장착 연결을 해제하고 아래 수량으로 재고를 변경합니다.' : '처분 전 재고와 장착 연결을 복구합니다.')
  for (const [id,n] of pairs) {
    const part=items.find(i=>i.id===id)
    if (!part || part.disposal_price!=null) throw new Error('처분된 부품의 상태를 먼저 확인해 주세요.')
    lines.push(`${part.name} (#${id})  ${part.quantity} → ${part.quantity+n}`)
  }
  return window.confirm([...lines,'저장할까요?'].join('\n'))
}

export function edit({ dialog, db, items, item, category, onSaved, onCancel }) {
  let data = item ?? { category: category || 'Keyboard', currency: 'KRW', quantity: 1 }
  const photos = item ? db.photos(item.id) : []
  let urls = []
  let busy = false
  const title = item ? '소장품 수정' : '소장품 등록'
  dialog.innerHTML = `<form class="editor" autocomplete="off">
    <header><h2 id="dialog-title">${title}</h2><button type="button" aria-label="닫기">×</button></header>
    <section></section>
    <footer><span class="error" role="alert"></span>
      <a class="keylab-link" href="https://www.keylabdb.com/en/switches" target="_blank" rel="noopener noreferrer">KeyLab DB 열기 ↗</a>
      <button type="button">취소</button><button type="submit" class="primary">저장</button>
    </footer>
  </form>`
  const form = dialog.querySelector('form')
  const section = form.querySelector('section')
  const error = form.querySelector('.error')
  const save = form.querySelector('[type=submit]')
  const el = form.elements

  function release() {
    for (const url of urls) URL.revokeObjectURL(url)
    urls = []
  }
  function finish(id) {
    release()
    dialog.oncancel = null
    dialog.onpaste = null
    dialog.close()
    if (id == null) onCancel()
    else onSaved(id)
  }
  function cancel() {
    if (!busy) finish()
  }
  dialog.oncancel = event => {
    event.preventDefault()
    cancel()
  }
  form.querySelector('header button').onclick = cancel
  form.querySelector('footer button').onclick = cancel

  function showPhotos() {
    release()
    const tray = section.querySelector('.photos')
    tray.replaceChildren()
    if (!photos.length) tray.innerHTML='<small>여러 장을 선택하거나 여기로 끌어 놓으세요.</small>'
    photos.forEach((bytes, i) => {
      const url = URL.createObjectURL(new Blob([bytes]))
      urls.push(url)
      const cell = document.createElement('div')
      cell.innerHTML = `<img alt="사진 ${i + 1}" src="${url}">
        ${i ? '<button type="button" class="make-cover">대표 지정</button>' : '<small>대표 사진</small>'}
        <button type="button" aria-label="사진 ${i + 1} 제거">×</button>`
      if (i) cell.querySelector('button').onclick = () => {
        photos.unshift(photos.splice(i, 1)[0])
        showPhotos()
        tray.scrollLeft=0
      }
      cell.lastElementChild.onclick = () => {
        photos.splice(i, 1)
        showPhotos()
      }
      tray.append(cell)
    })
  }
  function pending(value) {
    busy = value
    section.inert = value
    save.disabled = value
  }
  async function addPhotos(files) {
    if (busy || !files.length) return
    pending(true)
    error.textContent = ''
    save.textContent = '사진 처리 중'
    try {
      const batch = []
      for (const file of files) batch.push(await compress(file))
      photos.push(...batch)
      showPhotos()
      const tray = section.querySelector('.photos')
      tray.scrollLeft=tray.scrollWidth
    } catch {
      error.textContent = '사진을 읽을 수 없습니다. JPG, PNG 또는 WebP 파일을 확인해 주세요.'
    } finally {
      pending(false)
      save.textContent = '저장'
    }
  }
  dialog.onpaste = event => {
    const images = Array.from(event.clipboardData.files).filter(f => f.type.startsWith('image/'))
    if (images.length) {
      event.preventDefault()
      addPhotos(images)
    }
  }
  function render() {
    section.onpaste = null
    section.innerHTML = formBody(data.category, data, items)
    section.scrollTop = 0
    error.textContent = ''
    for (const [key, value] of data.extra ?? []) addField(form, key, value)
    section.querySelector('#add-field').onclick = () => addField(form).focus()
    form.querySelector('.keylab-link').hidden = data.category !== 'Switch'
    for (const key of ['currency','disposal_currency']) {
      el[key].onchange = () => {
        const input = el[key+'_custom']
        input.disabled = input.hidden = !!el[key].value
        if (!input.disabled) input.focus()
      }
    }
    if (data.category === 'Keyboard') wireBoard(form,data)
    if (data.category === 'Switch') wireKeylab(form)
    const groups = new Set([...db.groups(data.category),
      ...items.filter(i=>i.category===data.category).map(i=>i.subgroup)].filter(Boolean))
    if (groups.size) {
      const menu = document.createElement('div')
      menu.id = 'options-subgroup'
      menu.role = 'listbox'
      menu.hidden = true
      for (const group of groups) {
        const option = document.createElement('div')
        option.textContent = group
        menu.append(option)
      }
      el.subgroup.parentElement.append(menu)
    } else el.subgroup.placeholder = '새 분류 입력'
    for (const box of section.querySelectorAll('.choice:has([role=listbox])')) wireChoice(box)
    if (data.category === 'Keycaps') {
      el.quantity.oninput = el.quantity.onchange = () => { section.querySelector('.sets span').textContent = el.quantity.value + '세트' }
      el.quantity.oninvalid = () => { section.querySelector('.sets').open = true }
    }
    wirePrice(el.price)
    wirePrice(el.disposal_price)
    showPhotos()
    section.querySelector('.paste-photo').onclick = async () => {
      try {
        const images = []
        for (const entry of await navigator.clipboard.read()) {
          const type = entry.types.find(t=>t.startsWith('image/'))
          if (type) images.push(await entry.getType(type))
        }
        if (images.length) await addPhotos(images)
        else error.textContent = '이미지를 먼저 복사해 주세요.'
      } catch { error.textContent = '이미지를 복사한 뒤 창 안에서 Ctrl+V를 눌러 주세요.' }
    }
    const drop = section.querySelector('.photo-rail')
    drop.ondragover = e => { e.preventDefault(); drop.classList.add('dragging') }
    drop.ondragleave = () => drop.classList.remove('dragging')
    drop.ondrop = e => {
      e.preventDefault()
      drop.classList.remove('dragging')
      addPhotos(Array.from(e.dataTransfer.files).filter(f => f.type.startsWith('image/')))
    }
    el.files.onchange = () => {
      addPhotos(Array.from(el.files.files))
      el.files.value = ''
    }
    el.category.onchange = () => {
      data = { category: el.category.value, quantity: el.quantity?.value || 1 }
      for (const key of ['name', 'maker', 'location', 'seller', 'currency', 'notes', 'purchase_date']) data[key] = el[key].value
      const price = el.price.value, disposal = el.disposal_price.value
      data.currency=currencyCode(form,'currency')
      data.disposal_currency=currencyCode(form,'disposal_currency')
      render()
      el.price.value = price
      el.disposal_price.value = disposal
      el.name.focus()
    }
  }
  form.onsubmit = async event => {
    event.preventDefault()
    if (busy) return
    let id
    try {
      const draft = readData(form, data)
      error.textContent = ''
      if (!confirmDisposal(item,draft,items)) return
      pending(true)
      id = await db.save(draft, photos)
    } catch (e) {
      error.textContent = e.message
      return
    } finally {
      pending(false)
    }
    finish(id)
  }
  render()
  dialog.showModal()
}
