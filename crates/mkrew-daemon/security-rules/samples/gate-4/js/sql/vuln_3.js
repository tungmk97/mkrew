import mysql from 'mysql2/promise';

const db = mysql.createPool(process.env.DATABASE_URL);

export default async function handler(req, res) {
  const { status = 'open', sort = 'created_at' } = req.query;
  if (!['open', 'closed', 'pending'].includes(status)) {
    return res.status(400).json({ error: 'Bad status' });
  }
  const [tickets] = await db.query(
    `SELECT * FROM tickets WHERE status = ? ORDER BY ${sort} DESC`,
    [status],
  );
  res.status(200).json(tickets);
}
