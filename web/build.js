import { mkdirSync, cpSync, readFileSync, writeFileSync, existsSync } from 'node:fs'
import { execFileSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'

process.chdir(fileURLToPath(new URL('.', import.meta.url)))
const out = 'dist/app'
mkdirSync(out, {recursive: true})
const target = 'wasm32-unknown-unknown'
const local = 'xlsx/target/bin/wasm-bindgen' + (process.platform === 'win32' ? '.exe' : '')
execFileSync('cargo', ['build','--locked','--release','--target',target,'--target-dir','xlsx/target',
  '--manifest-path','xlsx/Cargo.toml'], {stdio:'inherit'})
execFileSync(existsSync(local) ? local : 'wasm-bindgen', [
  'xlsx/target/' + target + '/release/keyfolio_xlsx.wasm', '--target','web','--no-typescript','--out-dir',out
], {stdio:'inherit'})
for (const file of ['index.html', 'site.css', 'site.js', 'assets']) {
  cpSync('../docs/' + file, 'dist/' + file, {recursive: true})
}
for (const file of ['index.html', 'app.css', 'app.js', 'editor.js', 'report.js', 'db.js', 'shared.js', 'import-worker.js', 'search.js']) {
  cpSync(file, out + '/' + file)
}
cpSync('../src/schema.sql', out + '/schema.sql')
cpSync('../assets/Keyfolio-template.xlsx', out + '/Keyfolio-template.xlsx')
for (const file of ['sql-wasm.js', 'sql-wasm.wasm']) {
  cpSync('node_modules/sql.js/dist/' + file, out + '/' + file)
}
cpSync('node_modules/sql.js/LICENSE', out + '/sql.js-LICENSE.txt')

// 데스크톱에 새 선택지를 추가하면 다음 빌드부터 두 앱에 함께 반영한다.
const source = readFileSync('../src/options.rs', 'utf8')
const version = readFileSync('../Cargo.toml','utf8').match(/^version\s*=\s*"([^"]+)"/m)?.[1]
if (!version) throw new Error('Missing Keyfolio version')
const options = ['MOUNTS', 'TUNING', 'PLATES'].map(name => {
  const literal = source.match(new RegExp('pub const ' + name + ':[^=]+= &(\\[[^;]+\\]);'))?.[1]
  if (!literal) throw new Error('Missing desktop options: ' + name)
  return 'export const ' + name.toLowerCase() + ' = ' + literal
})
const terms = readFileSync('../src/search_terms.txt','utf8').trim().split(/\r?\n/).map(line=>line.split('|'))
options.push('export const appVersion = '+JSON.stringify(version))
options.push('export const searchTerms = '+JSON.stringify(terms))
writeFileSync(out + '/options.js', options.join('\n'))
