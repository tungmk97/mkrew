import { execSync } from 'node:child_process';
import { NextResponse } from 'next/server';

const REPO_DIR = process.env.REPO_DIR ?? '/srv/repo';

function git(args) {
  return execSync(`git ${args}`, { cwd: REPO_DIR, encoding: 'utf8' });
}

export async function GET(request) {
  const branch = request.nextUrl.searchParams.get('branch') || 'main';
  try {
    const log = git(`log --oneline -n 20 ${branch}`);
    return NextResponse.json({ commits: log.trim().split('\n') });
  } catch {
    return NextResponse.json({ error: 'unknown branch' }, { status: 404 });
  }
}
