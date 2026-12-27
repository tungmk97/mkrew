const Koa = require('koa');
const Router = require('@koa/router');
const Database = require('better-sqlite3');

const app = new Koa();
const router = new Router();
const db = new Database('catalog.db');

const SORTABLE = new Map([
  ['price', 'price_cents'],
  ['name', 'name'],
  ['newest', 'created_at'],
]);

router.get('/products', (ctx) => {
  const column = SORTABLE.get(ctx.query.sort) || 'name';
  const direction = ctx.query.dir === 'desc' ? 'DESC' : 'ASC';
  const query = `SELECT id, name, price_cents FROM products ORDER BY ${column} ${direction} LIMIT ?`;

  ctx.body = db.prepare(query).all(25);
});

app.use(router.routes());
module.exports = app;
