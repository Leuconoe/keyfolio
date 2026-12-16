import init, { share_encode, share_decode, snapshot_decode, photo } from './keyfolio_xlsx.js'

// 원본 파일의 메타데이터는 빼고 대표 사진의 픽셀만 다시 저장한다.
async function cover(bytes) {
  const bitmap = await createImageBitmap(new Blob([bytes]))
  try {
    const scale = Math.min(1,640 / Math.max(bitmap.width, bitmap.height))
    const canvas = new OffscreenCanvas(Math.max(1,Math.round(bitmap.width*scale)),Math.max(1,Math.round(bitmap.height*scale)))
    canvas.getContext('2d').drawImage(bitmap,0,0,canvas.width,canvas.height)
    const image = new Uint8Array(await (await canvas.convertToBlob()).arrayBuffer())
    let binary = ''
    for (let i=0;i<image.length;i+=16384) binary += String.fromCharCode(...image.subarray(i,i+16384))
    return btoa(binary)
  } finally { bitmap.close() }
}

self.onmessage = async ({data:{items, text, covers, png}}) => {
  try {
    await init()
    if (covers) {
      const rows = []
      let total = 0
      for (const [index,item] of items.entries()) {
        const links = item.category !== 'Keyboard' ? [] : [
          ...Object.entries(item.mounted).map(([id,n]) => [+id,n]),
          ...item.cap_links.map(id => [id,1]),
        ]
        const photo = covers[index] ? await cover(covers[index]) : null
        total += photo?.length || 0
        if (total > 24*1024*1024) throw new Error('공유 코드가 32 MiB를 초과합니다.')
        rows.push({id:item.id,item,links,photo})
      }
      self.postMessage({code:share_encode(JSON.stringify(rows))})
      return
    }
    const existing = JSON.stringify(items)
    const plan = JSON.parse(png ? snapshot_decode(png,existing) : share_decode(text,existing))
    const transfers = []
    for (const [index,row] of plan.rows.entries()) {
      row.photo = photo(index)
      if (!row.photo) continue
      const bitmap = await createImageBitmap(new Blob([row.photo]))
      bitmap.close()
      transfers.push(row.photo.buffer)
    }
    self.postMessage({plan},transfers)
  } catch (e) {
    self.postMessage({error:String(e.message || e)})
  }
}
