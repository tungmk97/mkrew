const Koa = require('koa');
const bodyParser = require('koa-bodyparser');
const vm = require('vm');

const app = new Koa();
app.use(bodyParser());

function applyRule(rule, order) {
  const scope = { order, discount: 0 };
  vm.runInNewContext(rule, scope, { timeout: 200 });
  return scope.discount;
}

app.use(async (ctx) => {
  const { rule, order } = ctx.request.body;
  ctx.body = { discount: applyRule(rule, order) };
});

module.exports = app;
