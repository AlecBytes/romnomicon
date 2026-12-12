// Pure fixture generator. Run from repository root. No library, credentials or network.
import { createHash } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';

const systems = {
  atari2600: [9,'a26'], gb: [35,'gb'], gba: [59,'gba'], gbc: [9,'gbc'], gg: [22,'gg'],
  megadrive: [73,'md'], n64: [52,'z64'], nes: [25,'nes'], psx: [26,'chd'],
  sega32x: [15,'32x'], segacd: [11,'cue'], snes: [32,'sfc'],
};
const titles = {
  gb7: 'Copper Kite (Rev 1)', gb14: 'Glider Grove', gbc2: 'Lumen Lake', gbc7: 'Prism Orchard',
  gba26: 'Kettle Knight', gba30: 'Meteor Rally - Sky Circuit', gba40: 'Jade Lagoon',
  snes9: 'Honey Harbor', snes28: 'Star Quarry',
};
const colors = 'Amber Blue Coral Dusk Echo Frost Glass Jade Lunar Moss Nova Opal Plum Quartz Rain Solar Tide Velvet'.split(' ');
const nouns = 'Summit Harbor Pilot Diver Relay Bridge Arcade Caravan Circus Comet Beacon Valley Trail Workshop Station Meadow Ruins Festival Island Ridge Reef'.split(' ');
function hashes(path, size) {
  const digest = algorithm => createHash(algorithm).update('fixture:v1:' + path).digest('hex');
  return {size, crc: digest('sha256').slice(0,8), md5: digest('md5'), sha1: digest('sha1'), sha256: digest('sha256')};
}
const entries = [];
for (const [system, [count, ext]] of Object.entries(systems)) {
  for (let n = 1; n <= count; n++) {
    const i = entries.length;
    const series = system === 'gba' && n >= 8 && n <= 10 ? 'Cloudforge ' : '';
    const name = titles[system+n] ?? series + colors[i % colors.length] + ' ' + nouns[Math.floor(i/colors.length)];
    const type = system === 'psx' && n > 2 ? (n % 4 ? 'cue' : 'm3u') : ext;
    const multi = type === 'cue' || type === 'm3u';
    const base = system + '/' + (multi ? name + '/' : '') + name;
    const path = base + '.' + type;
    const files = [{path, hashes: hashes(path, multi ? 512 : type === 'chd' ? 120000000 : 8192 * (1 + i % 128))}];
    function add(suffix, size) {
      const part = base + suffix;
      files.push({path: part, hashes: hashes(part,size)});
    }
    if (type === 'cue') add('.bin', 2352 * 50000);
    if (type === 'm3u') for (const disc of [1,2]) add(' Disc ' + disc + '.chd', 90000000);
    const evidence = JSON.stringify({system, dataset:'Fixture v1', candidates:[{filename:name+'.'+type,strongHash:true}]});
    entries.push({id:'sample-'+system+'-'+n, path, status:'identified', hashes:files[0].hashes, files,
      sources:['C:\\Demo\\Sources\\'+path.replaceAll('/','\\')], evidence, boxArt:'assets/covers/'+system+'.png'});
  }
}
const output = 'src/demo/seed/library.json';
const seed = JSON.stringify({
  schemaVersion:1, generatedFrom:'Fictional catalog v1', artworkSource:'ROMnomicon geometric covers', entries
}, null, 1)+'\n';
if (process.argv.includes('--check')) {
  if (readFileSync(output, 'utf8').replaceAll('\r\n','\n') !== seed) throw Error('Regenerate demo fixtures');
} else {
  writeFileSync(output, seed);
}
