import { NextRequest } from 'next/server';

export async function GET(request: NextRequest) {
  const orderId = request.nextUrl.searchParams.get('order') ?? '';
  const html = [
    '<!doctype html>',
    '<meta charset="utf-8">',
    `<h1>Order ${orderId}</h1>`,
    '<p>Your receipt is being prepared.</p>',
  ].join('\n');

  return new Response(html, {
    headers: { 'Content-Type': 'text/html; charset=utf-8' },
  });
}
