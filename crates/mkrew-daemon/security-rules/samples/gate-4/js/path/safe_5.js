import { unlink } from 'node:fs/promises';
import path from 'node:path';
import { NextResponse } from 'next/server';

const UUID = /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i;

export async function DELETE(request, { params }) {
  const { id } = await params;
  if (!UUID.test(id)) {
    return NextResponse.json({ error: 'bad id' }, { status: 400 });
  }
  await unlink(path.join('/var/app/attachments', id)).catch(() => {});
  return NextResponse.json({ deleted: true });
}
