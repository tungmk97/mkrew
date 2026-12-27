import { NextResponse } from 'next/server';
import { loadCatalog } from '@/lib/catalog';

const cache = new Map();

export async function GET(request) {
  const locale = request.nextUrl.searchParams.get('locale') ?? 'en';

  let entry = cache.get(locale);
  if (!entry) {
    const catalog = await loadCatalog();
    entry = catalog.filter((item) => item.locales.includes(locale));
    if (entry.length > 0) {
      cache.set(locale, entry);
    }
  }
  return NextResponse.json({ items: entry });
}
