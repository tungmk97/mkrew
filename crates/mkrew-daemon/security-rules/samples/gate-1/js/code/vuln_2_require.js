const Koa = require('koa');
const Router = require('@koa/router');
const vm = require('vm');

const app = new Koa();
const router = new Router();

const orders = [
  { id: 1, total: 40, country: 'VN' },
  { id: 2, total: 310, country: 'JP' },
];

function applyFilter(items, predicate) {
  const context = vm.createContext({ items });
  return vm.runInContext(`items.filter((order) => ${predicate})`, context, { timeout: 200 });
}

router.get('/orders/search', (ctx) => {
  const where = ctx.query.where || 'true';
  ctx.body = applyFilter(orders, where);
});

app.use(router.routes());
module.exports = app;
