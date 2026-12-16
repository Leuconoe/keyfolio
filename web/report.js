import { appVersion } from './options.js'
import { compress } from './editor.js'

const privacy = '이미지도 공개됩니다. 개인 정보를 가려 주세요. 첨부 서버에는 90일간 보관됩니다.'
const endpoint = 'https://keyfolio-reports.n-leuconoe.workers.dev/report'
const issues = 'https://github.com/Leuconoe/keyfolio/issues'
const uncertain = '접수 결과를 확인할 수 없습니다. 다시 보내기 전에 이슈 목록을 확인해 주세요.'

// 전체 사용자 에이전트 문자열, 기기명, URL, 컬렉션 내용을 전송하지 않는다.
function environment() {
  const ua = navigator.userAgent
  const os = [/Android/,/iPhone|iPad|iPod/,/Windows/,/Macintosh/,/CrOS/,/Linux/]
    .findIndex(pattern=>pattern.test(ua))
  const platform = ['Android','iOS','Windows','macOS','ChromeOS','Linux'][os]
  const browsers = [
    ['Edge', /Edg(?:A|iOS)?\/(\d+)/], ['Firefox', /(?:Firefox|FxiOS)\/(\d+)/],
    ['Samsung Internet', /SamsungBrowser\/(\d+)/], ['Opera', /OPR\/(\d+)/],
    ['Chrome', /(?:Chrome|CriOS)\/(\d+)/], ['Safari', /Version\/(\d+).*Safari/]
  ]
  const match = browsers.find(([,pattern])=>pattern.test(ua))
  const browser = match && match[0]+' '+ua.match(match[1])[1]
  return ['Keyfolio v'+appVersion,'Web',platform,browser].filter(Boolean).join(' · ')
}

async function screenshot(file) {
  if (!['image/png','image/jpeg','image/webp'].includes(file.type) || file.size>12*1024*1024) throw Error()
  let bytes = await compress(file)
  if (bytes.length>2*1024*1024) bytes = await compress(file,680)
  const blob = new Blob([bytes],{type:'image/png'})
  const src = await new Promise((resolve,reject)=>{
    const reader = new FileReader()
    reader.onload = ()=>resolve(reader.result)
    reader.onerror = reject
    reader.readAsDataURL(blob)
  })
  return {src,blob}
}

async function sendReport(draft, images) {
  const controller = new AbortController()
  const timeout = setTimeout(()=>controller.abort(),images.length ? 60000 : 20000)
  try {
    let payload = {headers:{'Content-Type':'application/json'},body:JSON.stringify(draft)}
    if (images.length) {
      const body = new FormData()
      body.set('title',draft.title)
      body.set('body',draft.body)
      for (const {blob} of images) body.append('image',blob,'screen.png')
      payload = {body}
    }
    const res = await fetch(images.length ? endpoint+'/images' : endpoint, {
      method:'POST', redirect:'error', credentials:'omit', referrerPolicy:'no-referrer',
      ...payload, signal:controller.signal
    })
    if (res.status === 201) {
      const {number} = await res.json()
      if (Number.isSafeInteger(number) && number>0) return {number}
    }
    if (res.status === 429) return {error:'접수 요청이 많습니다. 1분 후 다시 시도해 주세요.'}
    if (images.length && [400,404,413,415,503].includes(res.status)) return {error:'이미지를 접수할 수 없습니다. 잠시 후 다시 시도하거나 GitHub에서 직접 첨부해 주세요.'}
    if ([400,413,422].includes(res.status)) return {error:'제목과 본문 길이, 인증 정보 포함 여부를 확인해 주세요.'}
    if (res.status === 503) return {error:'현재 비회원 접수가 어렵습니다. GitHub에서 직접 작성해 주세요.'}
    return {error:uncertain}
  } catch {
    return {error:uncertain}
  } finally { clearTimeout(timeout) }
}

export function reportIssue(dialog,modal,settings) {
  dialog.close()
  modal('이슈 리포트', `
    <div class="report">
      <p>GitHub에 공개되는 글입니다. 개인 정보와 인증 정보는 빼 주세요.</p>
      <div id="report-fields">
        <label>제목<input id="report-title" placeholder="어떤 문제가 발생했나요?" maxlength="100" autofocus></label>
        <label>내용<textarea id="report-body" rows="5" placeholder="재현 순서, 기대한 결과, 실제 결과를 적어 주세요."></textarea></label>
        <div class="photo-heading"><strong>이미지 첨부 <span id="report-count">0/3</span></strong>
          <button id="report-paste" class="paste-photo">이미지 붙여넣기 <kbd>Ctrl+V</kbd></button>
        </div>
        <div class="photo-rail">
          <label class="photo-add"><span>+</span><input id="report-file" aria-label="이미지 추가" type="file" accept="image/png,image/jpeg,image/webp" multiple></label>
          <div class="photos"></div>
        </div>
        <p id="report-notice" hidden>${privacy}<br>이미지는 비회원 신고에만 포함됩니다. GitHub에서 직접 작성할 때는 웹사이트에서 첨부해 주세요.</p>
        <label class="check"><input id="report-include" type="checkbox" checked>기본 환경 정보 포함</label>
        <small id="report-env"></small>
      </div>
      <div id="report-preview" hidden>
        <h3>공개할 내용</h3>
        <strong></strong><p></p>
        <div id="report-images"></div>
        <label class="check"><input id="report-agree" type="checkbox">공개 이슈로 등록하는 데 동의합니다</label>
      </div>
      <div id="report-status" role="status"></div>
      <div class="row" id="report-links">
        <a href="${issues}" target="_blank" rel="noopener noreferrer">이슈 목록 ↗</a>
        <button id="report-copy">내용 복사</button>
        <button id="report-github" title="입력한 내용은 브라우저 방문 기록에 남을 수 있습니다.">GitHub에서 작성 ↗</button>
      </div>
    </div>`,
    '<button id="report-back">설정</button><button class="primary" id="report-next">비회원 신고 미리보기</button>')
  const get = selector => dialog.querySelector(selector)
  const fields = get('#report-fields')
  const info = get('#report-env')
  const include = get('#report-include')
  const preview = get('#report-preview')
  const agree = get('#report-agree')
  const status = get('#report-status')
  const next = get('#report-next')
  const back = get('#report-back')
  const links = get('#report-links')
  const close = get('[data-close]')
  info.textContent = environment()
  include.onchange = () => { info.hidden = !include.checked }
  let draft = null
  const images = []
  const rail = get('.photo-rail')
  const picker = get('#report-file')
  const paste = get('#report-paste')
  const gallery = get('.photos')
  const github = get('#report-github')
  const notice = get('#report-notice')
  const count = get('#report-count')
  const previews = get('#report-images')
  function redraw() {
    gallery.replaceChildren()
    previews.replaceChildren()
    count.textContent = images.length+'/3'
    notice.hidden = !images.length
    github.disabled = !!images.length
    picker.parentElement.hidden = picker.disabled = paste.disabled = images.length>=3
    if (images.length) previews.append(privacy)
    images.forEach(({src},i)=>{
      const box = document.createElement('div')
      const img = new Image()
      img.alt = '첨부 화면 '+(i+1)
      img.src = src
      const remove = document.createElement('button')
      remove.textContent = '×'
      remove.setAttribute('aria-label',img.alt+' 제거')
      remove.onclick = ()=>{
        images.splice(i,1)
        agree.checked = false
        status.textContent = ''
        redraw()
      }
      box.append(img,remove)
      gallery.append(box)
      previews.append(img.cloneNode())
    })
  }
  async function add(files) {
    if (draft || next.disabled || !files.length) return
    if (images.length+files.length>3) {
      status.textContent = '이미지는 최대 3장까지 첨부할 수 있습니다.'
      status.scrollIntoView({block:'nearest'})
      return
    }
    status.textContent = '이미지를 준비하고 있습니다.'
    agree.checked = false
    rail.inert = paste.disabled = github.disabled = next.disabled = true
    try {
      const batch = []
      for (const file of files) batch.push(await screenshot(file))
      images.push(...batch)
      status.textContent = ''
    } catch {
      status.textContent = '이미지를 확인해 주세요. PNG, JPG, WebP 파일은 장당 12MB까지 선택할 수 있습니다.'
      status.scrollIntoView({block:'nearest'})
    } finally {
      rail.inert = next.disabled = false
      redraw()
    }
  }
  picker.onchange = ()=>{ add(Array.from(picker.files)); picker.value='' }
  rail.ondragover = e=>{e.preventDefault(); rail.classList.add('dragging')}
  rail.ondragleave = ()=>rail.classList.remove('dragging')
  rail.ondrop = e=>{
    e.preventDefault()
    rail.classList.remove('dragging')
    add(Array.from(e.dataTransfer.files))
  }
  get('section').onpaste = e=>{
    const files = Array.from(e.clipboardData.files).filter(f=>f.type.startsWith('image/'))
    if (files.length) { e.preventDefault(); add(files) }
  }
  paste.onclick = async ()=>{
    try {
      const files = []
      for (const entry of await navigator.clipboard.read()) {
        const type = entry.types.find(t=>t.startsWith('image/'))
        if (type) files.push(await entry.getType(type))
      }
      if (files.length) await add(files)
      else status.textContent = '이미지를 먼저 복사해 주세요.'
    } catch { status.textContent = '이미지를 복사한 뒤 내용 입력란에서 Ctrl+V를 눌러 주세요.' }
  }

  function read() {
    status.textContent = ''
    const title = get('#report-title').value.trim()
    const text = get('#report-body').value.trim()
    const body = include.checked ? text+'\n\n---\n'+info.textContent : text
    if (!title || !text) status.textContent = '제목과 내용을 모두 작성해 주세요.'
    else if (title.length>100 || body.length>3000 || new TextEncoder().encode(JSON.stringify({title,body})).length>16384)
      status.textContent = '제목은 100자, 환경 정보를 포함한 내용은 3,000자까지입니다. 내용을 줄여 주세요.'
    else if (/(github_pat_|gh[pousr]_|-----BEGIN .*PRIVATE KEY|bearer )/i.test(title+'\n'+body))
      status.textContent = '인증 정보로 보이는 문자열이 있습니다. 삭제 후 다시 시도해 주세요.'
    else return {title,body}
    status.scrollIntoView({block:'nearest'})
  }
  get('#report-copy').onclick = async () => {
    const data = draft || read()
    if (!data) return
    try {
      await navigator.clipboard.writeText('# '+data.title+'\n\n'+data.body)
      status.textContent = '신고서를 복사했습니다.'
    } catch { status.textContent = '복사하지 못했습니다. 미리보기에서 직접 복사해 주세요.' }
  }
  get('#report-github').onclick = () => {
    const data = draft || read()
    if (!data) return
    const url = new URL(issues+'/new')
    url.search = new URLSearchParams(data)
    if (url.href.length > 7500) {
      status.textContent = '내용이 길어 빈 양식을 엽니다. 내용을 복사해서 붙여 넣어 주세요.'
      url.search = ''
    }
    window.open(url,'_blank','noopener,noreferrer')
  }
  back.onclick = () => {
    if (!draft) { dialog.close(); settings(); return }
    draft = null
    preview.hidden = true
    fields.hidden = next.disabled = agree.checked = false
    status.textContent = ''
    back.textContent = '설정'
    next.textContent = '비회원 신고 미리보기'
    get('#report-title').focus()
  }
  agree.onchange = () => { next.disabled = !agree.checked }
  next.onclick = async () => {
    if (!draft) {
      draft = read()
      if (!draft) return
      preview.querySelector('strong').textContent = draft.title
      preview.querySelector('p').textContent = draft.body
      fields.hidden = next.disabled = true
      preview.hidden = agree.checked = false
      back.textContent = '수정'
      next.textContent = '공개 이슈 등록'
      get('section').scrollTop = 0
      return
    }
    if (!agree.checked || next.disabled) return
    dialog.oncancel = e=>e.preventDefault()
    close.disabled = next.disabled = back.disabled = agree.disabled = links.inert = true
    status.textContent = '신고서를 보내고 있습니다.'
    const result = await sendReport(draft,images)
    dialog.oncancel = null
    close.disabled = back.disabled = agree.disabled = links.inert = agree.checked = false
    if (result.error) {
      status.textContent = result.error
      status.scrollIntoView({block:'nearest'})
      return
    }
    images.length = 0
    redraw()
    preview.hidden = links.hidden = next.hidden = true
    draft = null
    back.textContent = '설정'
    const link = document.createElement('a')
    link.href = issues+'/'+result.number
    link.target = '_blank'
    link.rel = 'noopener noreferrer'
    link.textContent = '등록한 이슈 #'+result.number+' 열기 ↗'
    status.replaceChildren('신고서를 등록했습니다. ',link)
  }
}
