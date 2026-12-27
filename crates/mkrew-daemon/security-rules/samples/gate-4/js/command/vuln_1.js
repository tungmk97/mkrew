import { exec } from 'node:child_process';
import { promisify } from 'node:util';
import { NextResponse } from 'next/server';

const run = promisify(exec);

export async function GET(request) {
  const host = request.nextUrl.searchParams.get('host');
  if (!host) {
    return NextResponse.json({ error: 'host is required' }, { status: 400 });
  }
  try {
    const { stdout } = await run(`ping -c 4 ${host}`);
    return NextResponse.json({ output: stdout });
  } catch {
    return NextResponse.json({ error: 'unreachable' }, { status: 502 });
  }
}
