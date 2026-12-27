const Koa = require('koa') as typeof import('koa');
const send = require('koa-send') as typeof import('koa-send');
const path = require('path') as typeof import('path');

const app = new Koa();
const ASSETS = path.join(__dirname, 'assets');

app.use(async (ctx, next) => {
  if (!ctx.path.startsWith('/static/')) {
    return next();
  }
  await send(ctx, ctx.path.slice('/static/'.length), {
    root: ASSETS,
    maxage: 86_400_000,
  });
});

module.exports = app;
