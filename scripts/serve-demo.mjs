#!/usr/bin/env node
// Serves a built web demo under /romnomicon/, the same project path GitHub Pages
// uses, so browser tests exercise the real base href and asset URLs.
//
//   node scripts/serve-demo.mjs [dist/romnomicon-demo/browser] [port]
//
// Static files only: no rewrites, no other paths. Anything outside /romnomicon/
// or missing returns 404, so tests catch broken asset URLs.
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';

const root = path.resolve(process.argv[2] ?? 'dist/romnomicon-demo/browser');
const port = Number(process.argv[3] ?? 4310);
const base = process.argv[4] || '/romnomicon/';
const types = {
  '.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8', '.css': 'text/css; charset=utf-8',
  '.png': 'image/png', '.svg': 'image/svg+xml', '.ttf': 'font/ttf', '.txt': 'text/plain; charset=utf-8',
  '.json': 'application/json', '.ico': 'image/x-icon',
};

if (!fs.existsSync(path.join(root, 'index.html'))) {
  console.error(`No demo build in ${root}. Run "npm run build:demo" first.`);
  process.exit(1);
}

http.createServer((request, response) => {
  const url = new URL(request.url ?? '/', 'http://localhost');
  const notFound = () => { response.writeHead(404, { 'content-type': 'text/plain' }); response.end('Not found'); };
  if (!url.pathname.startsWith(base)) return notFound();
  let file = path.resolve(root, decodeURIComponent(url.pathname.slice(base.length)) || 'index.html');
  if (file !== root && !file.startsWith(root + path.sep)) return notFound();
  if (fs.existsSync(file) && fs.statSync(file).isDirectory()) file = path.join(file, 'index.html');
  if (!fs.existsSync(file)) return notFound();
  response.writeHead(200, { 'content-type': types[path.extname(file).toLowerCase()] ?? 'application/octet-stream' });
  fs.createReadStream(file).pipe(response);
}).listen(port, 'localhost', () => console.log(`Serving ${root} at http://localhost:${port}${base}`));
