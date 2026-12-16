// Read-only triage. Never execute issue text or follow arbitrary links in reports.
import { execFileSync } from 'node:child_process'
import { mkdir, writeFile } from 'node:fs/promises'
import { fileURLToPath } from 'node:url'

const repo = 'Leuconoe/keyfolio'
const clean = text => String(text || '').replace(/[\u0000-\u0008\u000b-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069]/g,'')
const images = text => [...new Set(String(text).split('\n').flatMap(line => {
  const match = /^!\[첨부 화면 [1-3]\]\((https:\/\/keyfolio-reports\.n-leuconoe\.workers\.dev\/attachments\/[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}\.png)\)\r?$/.exec(line)
  return match ? [match[1]] : []
}))].slice(0,3)

function issue(args, fields) {
  return JSON.parse(execFileSync('gh',['issue',...args,'--repo',repo,'--json',fields],{
    encoding:'utf8',maxBuffer:8*1024*1024
  }))
}

async function download(url, directory) {
  const response = await fetch(url,{redirect:'error',signal:AbortSignal.timeout(20000)})
  if (!response.ok || response.headers.get('content-type') !== 'image/png') {
    throw Error('이미지를 불러오지 못했습니다. 보관 기간이 지났는지 확인하세요.')
  }
  const data = Buffer.from(await response.arrayBuffer())
  if (data.length>2097152 || data.subarray(0,8).toString('hex') !== '89504e470d0a1a0a') {
    throw Error('첨부 형식을 확인하세요.')
  }
  const dest = new URL(url.split('/').pop(),directory)
  await mkdir(directory,{recursive:true})
  try { await writeFile(dest,data,{flag:'wx'}) }
  catch(e) { if(e.code !== 'EEXIST') throw e }
  console.log(fileURLToPath(dest))
}

async function review(args) {
  if (!args.length) {
    const open = issue(['list','--state','open','--limit','100'],'number,title,updatedAt,labels')
    if (!open.length) console.log('열린 이슈가 없습니다.')
    for (const item of open) console.log('#'+item.number,item.updatedAt.slice(0,10),clean(item.title),
      ...item.labels.map(label=>'['+clean(label.name)+']'))
    return
  }
  const [number,option] = args
  if (!/^[1-9]\d{0,9}$/.test(number) || args.length>2 || (option && option!=='--images'))
    throw Error('사용법: node scripts/issues.mjs [번호] [--images]')
  const item = issue(['view',number],'number,title,state,body,comments,url')
  console.log('#'+item.number,item.state,clean(item.title),clean(item.url))
  console.log(clean(item.body))
  for (const comment of item.comments) console.log('\n'+clean(comment.author?.login),clean(comment.body))
  const urls = images(item.body)
  console.log('\nKeyfolio 첨부 화면 '+urls.length+'장')
  if (option === '--images') {
    const directory = new URL('../target/issue-review/'+number+'/',import.meta.url)
    for (const url of urls) await download(url,directory)
  }
}
review(process.argv.slice(2)).catch(e=>{console.error(clean(e.message)); process.exitCode=1})
