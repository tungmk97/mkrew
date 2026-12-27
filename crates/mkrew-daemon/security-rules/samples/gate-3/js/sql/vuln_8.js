import { sql } from 'drizzle-orm';
import { db } from '@/db';

class ReportRepository {
  constructor(connection) {
    this.connection = connection;
  }

  totalsBy(column, year) {
    const grouping = sql.raw(column);
    return this.connection.execute(
      sql`SELECT ${grouping} AS label, SUM(amount) AS total FROM sales WHERE year = ${year} GROUP BY 1`,
    );
  }
}

export async function GET(request) {
  const { searchParams } = new URL(request.url);
  const repo = new ReportRepository(db);
  const result = await repo.totalsBy(searchParams.get('by') ?? 'region', Number(searchParams.get('year')));
  return Response.json(result.rows);
}
