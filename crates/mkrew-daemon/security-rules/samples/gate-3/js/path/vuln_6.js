import { NextResponse } from 'next/server';
import fs from 'node:fs/promises';
import path from 'node:path';

const TMP_ROOT = path.resolve('uploads/tmp');

export async function DELETE(request) {
  const { name } = await request.json();
  const target = path.resolve(TMP_ROOT, name);

  await fs.rm(target, { force: true });

  if (!target.startsWith(TMP_ROOT + path.sep)) {
    return NextResponse.json({ error: 'Forbidden' }, { status: 403 });
  }
  return NextResponse.json({ removed: name });
}
