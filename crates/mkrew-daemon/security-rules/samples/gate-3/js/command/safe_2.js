'use server';

import { spawnSync } from 'node:child_process';

const BRANCHES = new Set(['main', 'staging', 'release']);

export async function loadHistory(prevState, formData) {
  const branch = String(formData.get('branch') ?? 'main');
  if (!BRANCHES.has(branch)) {
    return { error: 'Unknown branch' };
  }
  const result = spawnSync('git', ['log', '--oneline', '-n', '20', branch], {
    cwd: '/srv/repos/storefront',
    encoding: 'utf8',
  });
  if (result.status !== 0) {
    return { error: 'git failed' };
  }
  return { commits: result.stdout.trim().split('\n') };
}
