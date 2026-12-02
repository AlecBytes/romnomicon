#!/usr/bin/env node
// Fails when the Tauri commands registered in src-tauri/src/main.rs and the
// typed command map in src/backend/commands.ts disagree. Together with the
// compile-time check that DemoBackend implements every map key, this keeps the
// desktop backend, the shared UI contract and the web demo in step.
'use strict';

const fs = require('node:fs');
const path = require('node:path');

const root = path.resolve(__dirname, '..');
const read = file => fs.readFileSync(path.join(root, file), 'utf8');

const main = read('src-tauri/src/main.rs');
const handler = main.match(/generate_handler!\[([\s\S]*?)\]\s*\)/);
if (!handler) {
  console.error('Could not find tauri::generate_handler![...] in src-tauri/src/main.rs.');
  process.exit(1);
}
const rust = new Set(
  handler[1]
    .replace(/#\[[^\]]*\]/g, '')
    .replace(/\/\/.*$/gm, '')
    .split(',')
    .map(entry => entry.trim().split('::').pop())
    .filter(Boolean),
);

const commands = read('src/backend/commands.ts');
const body = commands.match(/export interface BackendCommands \{([\s\S]*?)\n\}/);
if (!body) {
  console.error('Could not find "export interface BackendCommands" in src/backend/commands.ts.');
  process.exit(1);
}
const typed = new Set([...body[1].matchAll(/^\s+([a-z0-9_]+): Command</gm)].map(match => match[1]));

const missingFromMap = [...rust].filter(name => !typed.has(name)).sort();
const missingFromRust = [...typed].filter(name => !rust.has(name)).sort();
if (missingFromMap.length || missingFromRust.length) {
  if (missingFromMap.length) {
    console.error('Registered in src-tauri/src/main.rs but missing from src/backend/commands.ts:');
    for (const name of missingFromMap) console.error(`  ${name}`);
  }
  if (missingFromRust.length) {
    console.error('Typed in src/backend/commands.ts but not registered in src-tauri/src/main.rs:');
    for (const name of missingFromRust) console.error(`  ${name}`);
  }
  console.error('Update the command map and DemoBackend together (docs/ARCHITECTURE.md#frontend-backend-boundary).');
  process.exit(1);
}
console.log(`Command contract check passed: ${rust.size} Tauri commands match the typed command map.`);
