const Koa = require('koa');
const Router = require('@koa/router');

interface Ctx {
  query: { ref?: string };
  type: string;
  body: unknown;
}

const app = new Koa();
const router = new Router();

router.get('/signup', (ctx: Ctx) => {
  const referrer = ctx.query.ref ?? '';
  ctx.type = 'html';
  ctx.body = [
    '<form method="post" action="/signup">',
    `<input type="hidden" name="ref" value="${referrer}">`,
    '<input type="email" name="email" required>',
    '<button>Join</button></form>',
  ].join('\n');
});

app.use(router.routes());
module.exports = app;
