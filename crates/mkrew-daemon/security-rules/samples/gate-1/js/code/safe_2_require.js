const Koa = require('koa');
const Router = require('@koa/router');
const vm = require('vm');

const app = new Koa();
const router = new Router();

const shippingScript = new vm.Script('Math.ceil(weight) * rate + handling');

router.get('/shipping/quote', (ctx) => {
  const sandbox = {
    weight: Number(ctx.query.weight) || 1,
    rate: 4.5,
    handling: ctx.query.express === '1' ? 12 : 3,
  };

  ctx.body = { total: shippingScript.runInNewContext(sandbox) };
});

app.use(router.routes());
module.exports = app;
