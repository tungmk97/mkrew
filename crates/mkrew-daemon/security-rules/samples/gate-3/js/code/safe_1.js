import { NextResponse } from 'next/server';

export async function POST(request) {
  const { payload } = await request.json();
  let settings;
  try {
    settings = JSON.parse(payload);
  } catch {
    return NextResponse.json({ error: 'Invalid JSON' }, { status: 422 });
  }
  const theme = settings?.theme === 'dark' ? 'dark' : 'light';
  return NextResponse.json({ theme });
}
