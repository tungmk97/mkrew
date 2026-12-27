import { spawn } from 'node:child_process';
import { NextResponse } from 'next/server';

function convertCommand({ source, width }) {
  return ['convert', `/srv/uploads/${source}`, '-resize', `${width}x`, '/tmp/thumb.png'].join(' ');
}

export async function POST(request) {
  const body = await request.json();
  const job = { source: body.file, width: Number(body.width) || 200 };

  const code = await new Promise((resolve) => {
    const child = spawn(convertCommand(job), { shell: true });
    child.on('close', resolve);
  });

  return NextResponse.json({ ok: code === 0 });
}
