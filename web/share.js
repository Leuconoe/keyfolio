import { categories, escapeHTML as esc } from './shared.js'

export function share({dialog,modal,db,items,specs,refresh,notify}) {
  dialog.close()
  modal('컬렉션 공유', `
    <h3>내 컬렉션 내보내기</h3>
    <p>품목, 기본 사양, 장착 관계와 대표 사진 한 장만 공유합니다. 구매 정보, 보관 위치, 메모와 사용자 항목은 제외합니다.</p>
    <p class="muted">Base64는 암호화되지 않습니다. 사진과 품목명을 확인하고 공유하세요.</p>
    <div class="row">
      <button id="generate">Base64 만들기</button>
      <button id="copy-share" disabled>코드 복사</button>
      <button id="save-share" disabled>파일 저장</button>
    </div>
    <h3>공유 컬렉션 보기</h3>
    <p>코드를 붙여넣거나 Base64 파일 또는 Keyfolio 스냅샷 원본 PNG를 열면 저장 없이 볼 수 있습니다.</p>
    <textarea id="share-code" aria-label="공유 코드" rows="2" spellcheck="false" placeholder="Base64 코드 붙여넣기"></textarea>
    <input id="share-file" type="file" accept=".txt,.b64,.png" aria-label="공유 파일 열기">
    <button id="view-share" hidden>미리보기</button>
    <p role="status" id="share-status"></p>
    <label class="check" hidden><input id="share-duplicates" type="checkbox">중복 후보와 연결된 품목도 새로 추가</label>
    <div id="share-list"></div>`,
    '<button class="primary" id="add-share" disabled>확인한 품목 추가</button>')
  const $ = s => dialog.querySelector(s)
  const area = $('#share-code'), status = $('#share-status'), list = $('#share-list')
  const add = $('#add-share'), duplicates = $('#share-duplicates'), error = $('.error')
  const urls = []
  let plan, worker, code
  function reset() {
    worker?.terminate()
    for (const url of urls) URL.revokeObjectURL(url)
    urls.length = 0
    plan = null
    add.disabled = duplicates.parentElement.hidden = true
    duplicates.checked = false
    status.textContent = error.textContent = list.textContent = ''
  }
  function updateCount() {
    const count = plan.rows.filter(r => duplicates.checked || !r.skip).length
    status.textContent = `전체 ${plan.rows.length}개 품목 · 추가 ${count}개 · 제외 ${plan.rows.length-count}개`
    add.disabled = !count
    for (const [i,entry] of Array.from(list.children).entries()) {
      entry.querySelector('small').hidden = duplicates.checked || !plan.rows[i].skip
    }
  }
  function preview(data) {
    plan = data
    duplicates.parentElement.hidden = !data.rows.some(row=>row.skip)
    const names = new Map(data.rows.map(r=>[r.key,r.item.name]))
    list.innerHTML = data.rows.map(({item,links,photo}) => {
      const url = photo && URL.createObjectURL(new Blob([photo]))
      if (url) urls.push(url)
      const fields = [item.subgroup, item.custom && '커스텀', ...specs(item).filter(([,v])=>v).map(([k,v])=>k+' '+v),
        ...links.map(([id,n])=>names.get(id)+' × '+n)].filter(Boolean)
      return `<article>${url ? `<img src="${url}" loading="lazy" alt="">` : ''}
        <div><strong>${esc([item.maker,item.name].filter(Boolean).join(' '))}</strong> <small>제외</small>
        <div>${categories[item.category]} × ${item.quantity}</div>
        <span class="muted">${esc(fields.join(' · '))}</span></div></article>`
    }).join('')
    updateCount()
    status.scrollIntoView({block:'start'})
  }
  function run(payload) {
    reset()
    status.textContent = '처리 중…'
    worker = new Worker('./share-worker.js',{type:'module'})
    worker.onmessage = ({data}) => {
      worker.terminate()
      status.textContent = ''
      if (data.error) error.textContent = data.error
      else if (data.plan) preview(data.plan)
      else {
        code = data.code
        $('#copy-share').disabled = $('#save-share').disabled = false
        status.textContent = `공유 코드가 준비됐습니다. ${(code.length/1024).toFixed(1)} KiB`
      }
    }
    worker.onerror = () => { reset(); error.textContent='공유 데이터를 처리할 수 없습니다.' }
    worker.postMessage({items,...payload})
  }
  $('#generate').onclick = () => {
    let total = 0
    const covers = []
    for (const item of items) {
      const bytes = db.cover(item.id)
      total += bytes?.length || 0
      if (total>128*1024*1024) { error.textContent='대표 사진의 합계가 128 MiB를 초과합니다.'; return }
      covers.push(bytes)
    }
    run({covers})
  }
  $('#copy-share').onclick = async () => {
    try { await navigator.clipboard.writeText(code); status.textContent='공유 코드를 복사했습니다.' }
    catch { error.textContent='클립보드를 사용할 수 없습니다. 파일 저장을 이용하세요.' }
  }
  $('#save-share').onclick = () => {
    const link = document.createElement('a')
    link.href = URL.createObjectURL(new Blob([code],{type:'text/plain'}))
    link.download = 'Keyfolio-share.txt'
    link.click()
    setTimeout(()=>URL.revokeObjectURL(link.href),60000)
  }
  const max = 32*1024*1024
  function read(text) {
    if (text.length>max) {reset(); error.textContent='공유 코드가 32 MiB를 초과합니다.'; return}
    run({text})
  }
  area.oninput = () => {
    reset()
    $('#share-file').value=''
    $('#view-share').hidden = !area.value.trim()
  }
  area.onpaste = e => {
    const text = e.clipboardData.getData('text/plain')
    if (!text) return
    e.preventDefault()
    area.value=''
    $('#view-share').hidden=true
    $('#share-file').value=''
    read(text)
  }
  $('#share-file').onchange = async e => {
    reset()
    const file=e.target.files[0]
    if (!file) return
    area.value=''
    $('#view-share').hidden=true
    if (file.size>max) {error.textContent='공유 코드가 32 MiB를 초과합니다.';return}
    try {
      const payload = /\.png$/i.test(file.name) ? {png:new Uint8Array(await file.arrayBuffer())} : {text:await file.text()}
      if (dialog.open && area.isConnected && e.target.files[0]===file) run(payload)
    }
    catch {error.textContent='파일을 열 수 없습니다.'}
  }
  $('#view-share').onclick = () => read(area.value)
  duplicates.onchange = updateCount
  add.onclick = async () => {
    const prevent=e=>e.preventDefault()
    dialog.addEventListener('cancel',prevent)
    $('section').inert = $('[data-close]').disabled = add.disabled = true
    try {
      const n=await db.importSheet(plan,duplicates.checked)
      dialog.close()
      refresh()
      notify(`${n}개 품목을 추가했습니다.`)
    } catch (e) { error.textContent=e.message }
    finally {
      dialog.removeEventListener('cancel',prevent)
      if (area.isConnected) $('section').inert = $('[data-close]').disabled = add.disabled = false
    }
  }
  function cleanup() {
    if (dialog.open && area.isConnected) return
    reset()
    dialog.removeEventListener('close',cleanup)
  }
  dialog.addEventListener('close',cleanup)
}
