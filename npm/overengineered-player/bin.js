#!/usr/bin/env node
// Runs the player built for this machine, from the package npm installed for its platform.
const { spawnSync } = require('node:child_process');

const platform = `${process.platform}-${process.arch}`;
const exe = process.platform === 'win32' ? '.exe' : '';
let binary;
try {
  binary = require.resolve(`overengineered-player-${platform}/bin/overengineered-player${exe}`);
} catch {
  console.error(`overengineered-player has no build for ${platform}.`);
  process.exit(1);
}
const run = spawnSync(binary, process.argv.slice(2), { stdio: 'inherit' });
if (run.error) {
  console.error(run.error.message);
  process.exit(1);
}
process.exit(run.status ?? 1);
