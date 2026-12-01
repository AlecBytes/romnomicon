#!/usr/bin/env node
// Fails when shared frontend code imports the native runtime directly.
// Only the Tauri adapters in src/backend/tauri-*.ts may import @tauri-apps packages;
// everything else must go through the injected Backend and NativePlatform contracts.
'use strict';

const fs = require('node:fs');
const path = require('node:path');

const root = path.resolve(__dirname, '..');
const src = path.join(root, 'src');
const allowed = /^backend[\\/]tauri-[^\\/]+\.ts$/;
const nativeImport = /(?:from\s+|import\s*\(\s*|import\s+)['"]@tauri-apps\//;

function* sourceFiles(dir) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) yield* sourceFiles(full);
    else if (/\.(ts|js|mjs|cjs)$/.test(entry.name)) yield full;
  }
}

const violations = [];
for (const file of sourceFiles(src)) {
  const relative = path.relative(src, file);
  if (allowed.test(relative)) continue;
  fs.readFileSync(file, 'utf8').split(/\r?\n/).forEach((line, index) => {
    if (nativeImport.test(line)) violations.push(`src/${relative.replaceAll('\\', '/')}:${index + 1}: ${line.trim()}`);
  });
}

if (violations.length) {
  console.error('Native runtime imports outside src/backend/tauri-*.ts:');
  for (const violation of violations) console.error(`  ${violation}`);
  console.error('Use the injected Backend or NativePlatform instead (see docs/ARCHITECTURE.md#frontend-backend-boundary).');
  process.exit(1);
}
console.log('Native boundary check passed: only src/backend/tauri-*.ts imports @tauri-apps.');
