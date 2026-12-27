const Koa = require('koa') as typeof import('koa');
const knex = require('knex') as typeof import('knex').default;

const db = knex({ client: 'mysql2', connection: process.env.DB_URL });
const app = new Koa();

app.use(async (ctx) => {
  const minimum = Number(ctx.query.min) || 0;
  const region = String(ctx.query.region ?? 'eu');

  ctx.body = await db('stores')
    .where('region', region)
    .andWhereRaw('revenue >= ?', [minimum])
    .orderBy('revenue', 'desc');
});

module.exports = app;
