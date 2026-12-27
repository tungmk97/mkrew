'use server';

import { execSync } from 'node:child_process';

const REPO_DIR = '/srv/repos/storefront';
const BRANCH_PATTERN = /[a-z0-9\/_-]+/i;

export async function loadHistory(prevState, formData) {
  const branch = String(formData.get('branch') ?? 'main');
  if (!BRANCH_PATTERN.test(branch)) {
    return { error: 'Invalid branch name' };
  }
  const log = execSync(`git log --oneline -n 20 ${branch}`, {
    cwd: REPO_DIR,
    encoding: 'utf8',
  });
  return { commits: log.trim().split('\n') };
}
