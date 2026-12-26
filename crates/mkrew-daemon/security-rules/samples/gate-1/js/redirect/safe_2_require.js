const Koa = require('koa');
const Router = require('@koa/router');

const app = new Koa();
const router = new Router();
const APP_ORIGIN = 'https://app.example.com';

function resolveReturnUrl(value) {
  try {
    const url = new URL(value || '/', APP_ORIGIN);
    return url.origin === APP_ORIGIN ? url.href : APP_ORIGIN;
  } catch {
    return APP_ORIGIN;
  }
}

router.get('/sso/complete', (ctx) => {
  ctx.redirect(resolveReturnUrl(ctx.query.state));
});

app.use(router.routes());
module.exports = app;
