import { pool } from "../../lib/db";

export default async function handler(req, res) {
  const { email } = req.body;
  const [rows] = await pool.query("SELECT id FROM users WHERE email = ?", [email]);
  res.status(200).json({ exists: rows.length > 0 });
}
