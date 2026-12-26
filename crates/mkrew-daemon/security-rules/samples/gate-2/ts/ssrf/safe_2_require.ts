const Koa = require('koa') as typeof import('koa');
const { URL } = require('url') as typeof import('url');

const app = new Koa();
const ORIGIN = 'https://cdn.example.net';

app.use(async (ctx) => {
  const id = String(ctx.query.asset ?? '');
  if (!/^[A-Za-z0-9_-]{8,64}$/.test(id)) {
    ctx.throw(400, 'bad asset id');
  }
  const address = new URL(`/assets/${id}`, ORIGIN);
  const response = await fetch(address, { redirect: 'manual' });
  ctx.status = response.status;
  ctx.type = 'application/octet-stream';
  ctx.body = Buffer.from(await response.arrayBuffer());
});

module.exports = app;
