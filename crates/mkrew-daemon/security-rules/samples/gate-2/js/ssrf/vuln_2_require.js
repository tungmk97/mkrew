const Koa = require('koa');
const http = require('http');

const app = new Koa();

function proxyImage(target) {
  return new Promise((resolve, reject) => {
    http.get(target, resolve).on('error', reject);
  });
}

app.use(async (ctx) => {
  const source = ctx.query.src;
  const upstream = await proxyImage(source);
  ctx.status = upstream.statusCode;
  ctx.type = 'application/octet-stream';
  ctx.body = upstream;
});

module.exports = app;
