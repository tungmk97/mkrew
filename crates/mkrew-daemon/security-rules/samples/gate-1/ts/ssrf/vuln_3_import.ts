import { NextRequest, NextResponse } from 'next/server';

export async function GET(request: NextRequest) {
  const source = request.nextUrl.searchParams.get('src');
  if (!source) {
    return NextResponse.json({ error: 'src is required' }, { status: 400 });
  }

  const remote = await fetch(new URL(source), { cache: 'no-store' });
  const bytes = await remote.arrayBuffer();

  return new NextResponse(bytes, {
    headers: {
      'Content-Type': 'application/octet-stream',
      'Content-Disposition': 'attachment',
    },
  });
}
