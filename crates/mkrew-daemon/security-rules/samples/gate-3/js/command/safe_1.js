import { NextResponse } from 'next/server';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';

const run = promisify(execFile);
const HOSTNAME = /^[a-z0-9](?:[a-z0-9.-]{0,251}[a-z0-9])?$/i;

export async function GET(request) {
  const host = request.nextUrl.searchParams.get('host') ?? '';
  if (!HOSTNAME.test(host)) {
    return NextResponse.json({ error: 'invalid host' }, { status: 400 });
  }
  const { stdout } = await run('ping', ['-c', '3', host], { timeout: 10_000 });
  return NextResponse.json({ output: stdout });
}
