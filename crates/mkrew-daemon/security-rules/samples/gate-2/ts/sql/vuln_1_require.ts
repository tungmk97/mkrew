const express = require('express') as typeof import('express');
const { Pool } = require('pg') as typeof import('pg');

const pool = new Pool({ connectionString: process.env.DATABASE_URL });
export const audit = express.Router();

interface Window {
  from: string;
  to: string;
}

const rangeClause = ({ from, to }: Window) => `created_at BETWEEN '${from}' AND '${to}'`;

audit.get('/events', async (req, res) => {
  const range: Window = { from: String(req.query.from), to: String(req.query.to) };
  const { rows } = await pool.query(`SELECT * FROM audit_events WHERE ${rangeClause(range)}`);
  res.json(rows);
});
