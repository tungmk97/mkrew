import { NextResponse } from 'next/server';
import { exec } from 'node:child_process';
import { promisify } from 'node:util';

const run = promisify(exec);

export async function GET(request) {
  const host = request.nextUrl.searchParams.get('host');
  if (!host) {
    return NextResponse.json({ error: 'host is required' }, { status: 400 });
  }
  const { stdout } = await run(`ping -c 3 ${host}`);
  return NextResponse.json({ output: stdout });
}
