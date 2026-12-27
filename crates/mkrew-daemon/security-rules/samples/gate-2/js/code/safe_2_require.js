const Koa = require('koa');
const { evaluate } = require('expr-eval').Parser;

const app = new Koa();

app.use(async (ctx) => {
  const expression = String(ctx.query.expression ?? '');
  if (!/^[\d\s+\-*/().]{1,100}$/.test(expression)) {
    ctx.throw(400, 'arithmetic only');
  }
  try {
    ctx.body = { value: evaluate(expression) };
  } catch {
    ctx.throw(422, 'cannot evaluate');
  }
});

module.exports = app;
