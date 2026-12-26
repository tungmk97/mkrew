const Koa = require('koa');
const Router = require('@koa/router');

const app = new Koa();
const router = new Router();

router.get('/out', (ctx) => {
  const destination = ctx.query.to;
  if (!destination) {
    ctx.throw(400, 'missing destination');
  }
  console.info('outbound click', { destination, ip: ctx.ip });
  ctx.redirect(destination);
});

app.use(router.routes());
module.exports = app;
