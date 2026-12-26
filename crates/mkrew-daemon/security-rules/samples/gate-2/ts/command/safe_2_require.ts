const Koa = require('koa') as typeof import('koa');
const { spawn } = require('child_process') as typeof import('child_process');

const app = new Koa();

app.use(async (ctx) => {
  if (ctx.path !== '/archive') return;

  const year = Number(ctx.query.year);
  if (!Number.isInteger(year) || year < 2000 || year > 2100) {
    ctx.throw(400, 'year out of range');
  }

  const tar = spawn('tar', ['-cz', '-C', '/srv/invoices', String(year)]);
  ctx.type = 'application/gzip';
  ctx.attachment(`invoices-${year}.tar.gz`);
  ctx.body = tar.stdout;
});

module.exports = app;
