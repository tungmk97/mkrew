import { NextRequest, NextResponse } from 'next/server';
import { readFile } from 'node:fs/promises';
import path from 'node:path';

const EXPORT_DIR = path.join(process.cwd(), 'exports');

export async function GET(request: NextRequest) {
  const name = request.nextUrl.searchParams.get('name') ?? 'summary.csv';
  const data = await readFile(path.join(EXPORT_DIR, decodeURIComponent(name)));

  return new NextResponse(data, {
    headers: {
      'Content-Type': 'application/octet-stream',
      'Content-Disposition': 'attachment',
    },
  });
}
