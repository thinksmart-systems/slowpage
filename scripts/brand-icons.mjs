// Export native and web assets from the three leaves used by the NSH toolbar.
import { execFileSync } from 'node:child_process'
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { fileURLToPath } from 'node:url'

process.chdir(fileURLToPath(new URL('..', import.meta.url)))
const source = readFileSync('assets/icon/mark.svg', 'utf8')
const paths = source.match(/<path .*?\/>/)[0].replace('currentColor', '#121211')
const icon = (inset, radius, scale) => {
  const w = 1024 - inset * 2
  const offset = 512 - scale * 50
  return `<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">
  <rect x="${inset}" y="${inset}" width="${w}" height="${w}" rx="${radius}" fill="#ff4d00"/>
  <g transform="translate(${offset} ${offset}) scale(${scale})">${paths}</g>
</svg>\n`
}
const temp = mkdtempSync(tmpdir() + '/slowpage-brand-')
const native = 'assets/icon/Slowpage.svg'
const web = 'website/public'
function render(file) {
  execFileSync('cargo', ['run', '-q', '-p', 'spike-icon', '--', file, temp + '/set', temp])
}
function png(px) { return readFileSync(`${temp}/Slowpage-icon-${px}.png`) }
try {
  writeFileSync(native, icon(100, 190, 6))
  render(native)
  writeFileSync('assets/icon/Slowpage.png', png(1024))
  const badge = temp + '/badge.svg'
  writeFileSync(badge, icon(0, 210, 7.6))
  render(badge)
  writeFileSync(web + '/slowpage-icon.png', readFileSync(temp + '/set/icon_256x256.png'))
  const sizes = [16, 32, 64]
  const files = [png(16), png(32), readFileSync(temp + '/set/icon_32x32@2x.png')]
  const directory = Buffer.alloc(6 + 16 * files.length)
  directory.writeUInt16LE(1, 2)
  directory.writeUInt16LE(files.length, 4)
  let offset = directory.length
  files.forEach((file, i) => {
    const entry = 6 + i * 16
    directory[entry] = directory[entry + 1] = sizes[i]
    directory.writeUInt16LE(1, entry + 4)
    directory.writeUInt16LE(32, entry + 6)
    directory.writeUInt32LE(file.length, entry + 8)
    directory.writeUInt32LE(offset, entry + 12)
    offset += file.length
    if (i) writeFileSync(`${web}/favicon-${sizes[i]}.png`, file)
  })
  writeFileSync(web + '/favicon.ico', Buffer.concat([directory, ...files]))
  writeFileSync(badge, icon(0, 0, 7.6))
  render(badge)
  execFileSync('sips', ['-z', '180', '180', temp + '/Slowpage-icon-1024.png', '--out', web + '/apple-touch-icon.png'])
} finally {
  rmSync(temp, { recursive: true, force: true })
}
