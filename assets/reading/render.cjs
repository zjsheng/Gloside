// Optional asset rebuild: node assets/reading/render.cjs (requires sharp).
// The PNG sprite sheets and ICO are checked in, so cargo needs no Node setup.
const fs = require('node:fs');
const path = require('node:path');
const sharp = require('sharp');
const { logo, styles, colors } = require('./icons.json');
const file = name => path.join(__dirname, name);
function svg(size, units, content) {
  return Buffer.from(`<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 ${units} ${units}">${content}</svg>`);
}
function mark(p, size) {
  return svg(size, 40, logo.replace(/var\(--(\w+)\)/g, (_, key) => p[key]));
}

async function atlas(theme, index) {
  const p = colors[index];
  const mask = Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="836" height="318"><path fill="white" d="M0 318V22Q0 0 22 0h792q22 0 22 22v296Z"/></svg>');
  const {data,info} = await sharp(file(index ? `coast-${theme}.svg` : 'coast.svg'))
    .resize(836,318).ensureAlpha().composite([{input:mask, blend:'dest-in'}]).raw().toBuffer({resolveWithObject:true});
  // Discard only fine-grained noise in the low two bits of the illustration.
  // Keep the antialiasing mask and all UI glyph colors lossless.
  for (let i = 0; i < data.length; i++) if (i%4 !== 3) data[i] = (data[i] & 252) + 2;
  const image = await sharp(data,{raw:info}).png().toBuffer();
  const layers = [{input:image, left:0, top:0}, {input:mark(p,96), left:0, top:318}];
  Object.entries(styles).forEach(([name, {path, stroke, color}], i) => {
    const ink = ['leaf','sun','moon'][index] === name ? p.choice : p[color];
    const input = svg(48,24,`<g stroke="${ink}" fill="none" stroke-width="${stroke}" stroke-linecap="round" stroke-linejoin="round">${path}</g>`);
    layers.push({input, left:96 + i%15*48, top:318 + Math.floor(i/15)*48});
  });
  await sharp({create:{width:836,height:414,channels:4,background:'#00000000'}})
    .composite(layers).png({compressionLevel:9, adaptiveFiltering:false}).toFile(file(theme+'.png'));
}

async function ico() {
  const sizes = [16,20,24,32,40,48,64,96,128,256];
  const head = Buffer.alloc(6 + sizes.length * 16);
  head.writeUInt16LE(1,2);
  head.writeUInt16LE(sizes.length,4);
  const chunks = [head];
  let offset = head.length;
  for (const size of sizes) {
    const data = await sharp(mark(colors[0],512)).resize(size).png().toBuffer();
    const start = 6 + (chunks.length-1)*16;
    head[start] = head[start+1] = size%256;
    head.writeUInt16LE(1,start+4);
    head.writeUInt16LE(32,start+6);
    head.writeUInt32LE(data.length,start+8);
    head.writeUInt32LE(offset,start+12);
    chunks.push(data);
    offset += data.length;
  }
  fs.writeFileSync(file('../gloside.ico'), Buffer.concat(chunks));
}
Promise.all([ico(), ...['paper','white','dark'].map(atlas)]).catch(e=>{console.error(e);process.exitCode=1});
