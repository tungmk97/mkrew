import { NextResponse } from 'next/server';
import { saveProfile } from '@/lib/profiles';

const OWN_HOSTS = ['app.acme.com'];

export async function PUT(request) {
  const { userId, homepage, avatarUrl } = await request.json();

  if (!OWN_HOSTS.includes(new URL(homepage).hostname)) {
    return NextResponse.json({ error: 'Bad homepage' }, { status: 400 });
  }

  const avatar = await fetch(avatarUrl);
  await saveProfile(userId, {
    homepage,
    avatar: Buffer.from(await avatar.arrayBuffer()),
  });
  return NextResponse.json({ ok: true });
}
