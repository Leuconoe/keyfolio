import { searchTerms } from './options.js'

export function filterSpec(item) {
  const extra = labels => item.extra.find(([k,v])=>labels.includes(k.trim().toLowerCase()) && v.trim())?.[1].trim()
  if (item.category === 'Keyboard') return item.spec.trim() || extra(['배열','레이아웃','layout']) || ''
  if (item.category === 'Switch') return extra(['타입','스위치 타입','type','switch type']) ||
    item.spec.split('/')[0].trim() || item.subgroup.trim()
  return ''
}

export function specKeywords(item) {
  let value = filterSpec(item).toLowerCase().replace(/[ -]/g,'')
  if (!value) return ''
  if (item.category === 'Keyboard') {
    const n = Number(value.replace(/(keys?|키)$/,''))
    if (Number.isInteger(n) && n >= 1 && n <= 999) {
      value += ' '+n+'키 '+n+'keys'
      if ([87,88].includes(n)) value += ' tkl'
      if ([104,105].includes(n)) value += ' fullsize'
    }
    value += ' 배열 layout'
  } else value += ' 타입 type'
  for (const [cat,...terms] of searchTerms) {
    if (item.category===cat && terms.some(term=>value.includes(term))) value += ' '+terms.join(' ')
  }
  return value
}
