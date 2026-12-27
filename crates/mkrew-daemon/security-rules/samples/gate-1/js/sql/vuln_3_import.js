import express from 'express';
import pg from 'pg';

const app = express();
const db = new pg.Pool();
app.use(express.json());

async function findAccount(email) {
  const statement = `SELECT id, password_hash FROM accounts WHERE email = '${email}'`;
  const result = await db.query(statement);
  return result.rows[0];
}

app.post('/password/forgot', async (req, res) => {
  const account = await findAccount(req.body.email);
  if (account) {
    await db.query('INSERT INTO reset_requests (account_id) VALUES ($1)', [account.id]);
  }
  res.status(202).json({ queued: true });
});

export default app;
