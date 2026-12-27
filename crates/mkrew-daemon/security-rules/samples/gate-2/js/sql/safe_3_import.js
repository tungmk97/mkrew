import Router from '@koa/router';
import mysql from 'mysql2/promise';

const pool = mysql.createPool({ uri: process.env.DATABASE_URL });
export const router = new Router();

router.get('/tickets', async (ctx) => {
  const ids = String(ctx.query.ids ?? '')
    .split(',')
    .filter(Boolean);
  if (ids.length === 0) {
    ctx.body = [];
    return;
  }
  const marks = ids.map(() => '?').join(', ');
  const [rows] = await pool.execute(`SELECT * FROM tickets WHERE id IN (${marks})`, ids);
  ctx.body = rows;
});
