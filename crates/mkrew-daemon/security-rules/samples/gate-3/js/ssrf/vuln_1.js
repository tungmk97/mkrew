import { NextResponse } from 'next/server';
import * as cheerio from 'cheerio';

export async function GET(request) {
  const target = request.nextUrl.searchParams.get('url');
  if (!target) {
    return NextResponse.json({ error: 'url is required' }, { status: 400 });
  }
  const page = await fetch(target);
  const $ = cheerio.load(await page.text());
  return NextResponse.json({
    title: $('title').text(),
    description: $('meta[name="description"]').attr('content') ?? '',
  });
}
