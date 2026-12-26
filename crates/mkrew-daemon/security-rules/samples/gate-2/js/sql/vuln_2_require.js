const Koa = require('koa');
const Router = require('@koa/router');
const sqlite3 = require('sqlite3');

const db = new sqlite3.Database('shop.db');
const app = new Koa();
const router = new Router();

const findOrder = (reference) =>
  new Promise((resolve, reject) => {
    const statement = `SELECT * FROM orders WHERE reference = '${reference}'`;
    db.get(statement, (err, row) => (err ? reject(err) : resolve(row)));
  });

router.get('/orders/:reference', async (ctx) => {
  const order = await findOrder(ctx.params.reference);
  ctx.body = order ?? { error: 'not found' };
});

app.use(router.routes());
module.exports = app;
