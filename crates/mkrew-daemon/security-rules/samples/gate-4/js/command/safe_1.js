import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { isIP } from 'node:net';
import { NextResponse } from 'next/server';

const run = promisify(execFile);

export async function GET(request) {
  const address = request.nextUrl.searchParams.get('address') ?? '';
  if (!isIP(address)) {
    return NextResponse.json({ error: 'a valid IP is required' }, { status: 400 });
  }
  try {
    const { stdout } = await run('ping', ['-c', '4', address]);
    return NextResponse.json({ output: stdout });
  } catch {
    return NextResponse.json({ error: 'unreachable' }, { status: 502 });
  }
}
