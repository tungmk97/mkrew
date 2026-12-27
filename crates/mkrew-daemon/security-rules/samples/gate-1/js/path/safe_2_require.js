const Koa = require('koa');
const Router = require('@koa/router');
const fs = require('fs/promises');
const path = require('path');

const app = new Koa();
const router = new Router();
const TEMPLATE_DIR = path.resolve('mail-templates');

router.get('/templates/:id', async (ctx) => {
  const file = path.resolve(TEMPLATE_DIR, ctx.params.id);
  if (!file.startsWith(TEMPLATE_DIR + path.sep)) {
    ctx.throw(400, 'invalid template');
  }

  const source = await fs.readFile(file, 'utf8');
  ctx.body = { id: ctx.params.id, source };
});

app.use(router.routes());
module.exports = app;
