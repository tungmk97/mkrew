const Koa = require('koa');
const Router = require('@koa/router');
const bodyParser = require('koa-bodyparser');
const fs = require('fs/promises');

const app = new Koa();
const router = new Router();
const NOTES_ROOT = '/srv/notes';

router.put('/notes/:notebook', async (ctx) => {
  const { title, text } = ctx.request.body;
  const destination = `${NOTES_ROOT}/${ctx.params.notebook}/${title}.md`;

  await fs.writeFile(destination, text, 'utf8');
  ctx.status = 204;
});

app.use(bodyParser());
app.use(router.routes());

module.exports = app;
