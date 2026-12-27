const Koa = require('koa') as typeof import('koa');

const app = new Koa();

const SECTIONS = ['billing', 'security', 'notifications'] as const;

app.use(async (ctx, next) => {
  if (ctx.path !== '/settings') {
    return next();
  }
  const section = SECTIONS.find((name) => name === ctx.query.section) ?? 'billing';
  ctx.status = 301;
  ctx.redirect(`/account/${section}`);
});

module.exports = app;
