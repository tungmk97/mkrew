import mysql from 'mysql2/promise';

const db = mysql.createPool(process.env.DATABASE_URL);
const SORT_COLUMNS = { newest: 'created_at', priority: 'priority', title: 'title' };

export default async function handler(req, res) {
  const column = Object.hasOwn(SORT_COLUMNS, req.query.sort) ? SORT_COLUMNS[req.query.sort] : 'created_at';
  const [tickets] = await db.execute(
    `SELECT * FROM tickets WHERE status = ? ORDER BY ${column} DESC`,
    [String(req.query.status ?? 'open')],
  );
  res.status(200).json(tickets);
}
