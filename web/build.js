import { mkdirSync, cpSync, readFileSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

process.chdir(fileURLToPath(new URL('.', import.meta.url)))
const out = 'dist/app'
mkdirSync(out, {recursive: true})
for (const file of ['index.html', 'site.css', 'site.js', 'assets']) {
  cpSync('../docs/' + file, 'dist/' + file, {recursive: true})
}
for (const file of ['index.html', 'app.css', 'app.js', 'editor.js', 'db.js', 'shared.js']) {
  cpSync(file, out + '/' + file)
}
cpSync('../src/schema.sql', out + '/schema.sql')
for (const file of ['sql-wasm.js', 'sql-wasm.wasm']) {
  cpSync('node_modules/sql.js/dist/' + file, out + '/' + file)
}
cpSync('node_modules/sql.js/LICENSE', out + '/sql.js-LICENSE.txt')

// 데스크톱에 새 선택지를 추가하면 다음 빌드부터 두 앱에 함께 반영한다.
const source = readFileSync('../src/options.rs', 'utf8')
const options = ['MOUNTS', 'TUNING', 'PLATES'].map(name => {
  const literal = source.match(new RegExp('pub const ' + name + ':[^=]+= &(\\[[^;]+\\]);'))?.[1]
  if (!literal) throw new Error('Missing desktop options: ' + name)
  return 'export const ' + name.toLowerCase() + ' = ' + literal
})
writeFileSync(out + '/options.js', options.join('\n'))
