import { NextRequest, NextResponse } from 'next/server';
import { sql } from 'drizzle-orm';
import { db } from '@/lib/db';

export async function GET(request: NextRequest) {
  const metric = request.nextUrl.searchParams.get('metric') ?? 'views';
  const since = new Date(Date.now() - 7 * 86_400_000);

  const rows = await db.execute(sql`
    SELECT page, SUM(${sql.raw(metric)}) AS total
    FROM page_stats
    WHERE day >= ${since}
    GROUP BY page
    ORDER BY total DESC
  `);

  return NextResponse.json(rows);
}
