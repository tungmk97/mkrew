import { NextResponse } from 'next/server';
import { db } from '@/lib/db';
import { thumbnailQueue } from '@/lib/queue';

export async function POST(request) {
  const { fileId, width } = await request.json();
  const file = await db.file.findUnique({ where: { id: String(fileId) } });
  if (!file) {
    return NextResponse.json({ error: 'not found' }, { status: 404 });
  }
  const job = await thumbnailQueue.add('exec', {
    command: 'resize',
    fileId: file.id,
    width: Math.min(Number(width) || 200, 2000),
  });
  return NextResponse.json({ jobId: job.id }, { status: 202 });
}
