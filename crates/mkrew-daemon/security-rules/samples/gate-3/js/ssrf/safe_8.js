import { NextResponse } from 'next/server';

const CHANNELS = {
  billing: process.env.BILLING_WEBHOOK_URL,
  support: process.env.SUPPORT_WEBHOOK_URL,
};

export async function POST(request) {
  const { channel, message } = await request.json();
  if (!Object.hasOwn(CHANNELS, channel)) {
    return NextResponse.json({ error: 'Unknown channel' }, { status: 400 });
  }
  await fetch(CHANNELS[channel], {
    method: 'POST',
    body: JSON.stringify({ text: String(message) }),
  });
  return NextResponse.json({ delivered: true });
}
