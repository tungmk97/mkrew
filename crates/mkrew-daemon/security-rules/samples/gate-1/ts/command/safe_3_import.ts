import { NextRequest, NextResponse } from 'next/server';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';

const execFileAsync = promisify(execFile);
const REF_NAME = /^[A-Za-z0-9][A-Za-z0-9._/-]{0,100}$/;

export async function GET(request: NextRequest) {
  const ref = request.nextUrl.searchParams.get('ref') ?? 'main';
  if (!REF_NAME.exec(ref)) {
    return NextResponse.json({ error: 'bad ref' }, { status: 400 });
  }

  const { stdout } = await execFileAsync('git', ['rev-parse', '--verify', ref], {
    cwd: '/srv/repo',
  });
  return NextResponse.json({ sha: stdout.trim() });
}
