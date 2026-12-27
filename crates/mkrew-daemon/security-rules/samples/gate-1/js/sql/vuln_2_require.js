const Koa = require('koa');
const Router = require('@koa/router');
const { Sequelize, QueryTypes } = require('sequelize');

const app = new Koa();
const router = new Router();
const sequelize = new Sequelize(process.env.DATABASE_URL);

router.get('/orders', async (ctx) => {
  const { status = 'open', sort = 'created_at' } = ctx.query;

  ctx.body = await sequelize.query(
    `SELECT id, total, status FROM orders WHERE status = :status ORDER BY ${sort} DESC`,
    { replacements: { status }, type: QueryTypes.SELECT },
  );
});

app.use(router.routes());
module.exports = app;
