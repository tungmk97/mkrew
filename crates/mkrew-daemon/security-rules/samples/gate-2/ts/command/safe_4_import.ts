import { NextResponse, type NextRequest } from 'next/server';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';

const execFileAsync = promisify(execFile);
const SERVICES: Record<string, string> = {
  web: 'nginx.service',
  queue: 'worker.service',
  cache: 'redis.service',
};

export async function GET(request: NextRequest) {
  const key = request.nextUrl.searchParams.get('service') ?? 'web';
  if (!Object.hasOwn(SERVICES, key)) {
    return NextResponse.json({ error: 'unknown service' }, { status: 404 });
  }
  const { stdout } = await execFileAsync('systemctl', ['show', SERVICES[key], '--property=ActiveState']);
  return NextResponse.json({ state: stdout.trim().split('=')[1] });
}
