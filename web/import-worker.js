import init, { preview, snapshot_decode, photo } from './keyfolio_xlsx.js'

self.onmessage = async ({data:{file, items, snapshot}}) => {
  try {
    await init()
    const decode = snapshot ? snapshot_decode : preview
    const plan = JSON.parse(decode(new Uint8Array(await file.arrayBuffer()), JSON.stringify(items)))
    const transfer = []
    plan.rows.forEach((entry,index) => {
      if (entry.item.price != null && !Number.isSafeInteger(entry.item.price)) {
        plan.errors.push(entry.source + ' · 웹에서 정확히 표현할 수 없는 금액입니다.')
      }
      entry.photo = photo(index)
      if (entry.photo) transfer.push(entry.photo.buffer)
    })
    self.postMessage(plan, transfer)
  } catch (error) {
    self.postMessage({rows:[], errors:[String(error)]})
  }
}
