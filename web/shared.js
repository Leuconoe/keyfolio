export const categories = {
  Keyboard: '키보드', Switch: '스위치', Keycaps: '키캡 세트',
  Artisan: '아티산', Accessory: '액세서리·비품',
}

const entities = { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }
export function escapeHTML(value) {
  return String(value ?? '').replace(/[&<>"']/g, ch => entities[ch])
}

// SQLite의 정수 단위를 유지해 큰 금액의 소수점도 반올림하지 않는다.
export function money(price) {
  if (price == null) return ''
  const n = BigInt(price)
  const fraction = String(n % 10000n).padStart(4, '0').replace(/0+$/, '')
  return (n / 10000n).toLocaleString('en-US') + (fraction ? '.' + fraction : '')
}
