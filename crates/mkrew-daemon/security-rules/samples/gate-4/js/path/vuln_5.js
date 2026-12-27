import { unlink } from 'node:fs/promises';
import { NextResponse } from 'next/server';

export async function DELETE(request, { params }) {
  const { name } = await params;
  const decoded = decodeURIComponent(name);
  const cleaned = decoded.replace('../', '');
  try {
    await unlink(`/var/app/attachments/${cleaned}`);
  } catch (error) {
    console.error('unlink failed', error.code);
    return NextResponse.json({ deleted: false }, { status: 404 });
  }
  return NextResponse.json({ deleted: true });
}
