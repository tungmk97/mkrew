import { pool } from '@/lib/db';

export async function GET(request) {
  const raw = request.nextUrl.searchParams.get('page') ?? '1';
  const page = Number(raw);
  if (!Number.isInteger(page) || page < 1 || page > 10000) {
    return Response.json({ error: 'Invalid page' }, { status: 400 });
  }
  const offset = (page - 1) * 20;
  const { rows } = await pool.query(
    `SELECT id, title FROM posts ORDER BY published_at DESC LIMIT 20 OFFSET ${offset}`,
  );
  return Response.json({ page, rows });
}
