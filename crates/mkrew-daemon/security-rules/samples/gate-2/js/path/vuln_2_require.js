const Koa = require('koa');
const Router = require('@koa/router');
const fs = require('fs');

const app = new Koa();
const router = new Router();

router.get('/attachments/:name', (ctx) => {
  const location = `${process.env.UPLOAD_ROOT}/${ctx.params.name}`;
  if (!fs.existsSync(location)) {
    ctx.throw(404);
  }
  ctx.attachment(ctx.params.name);
  ctx.body = fs.createReadStream(location);
});

app.use(router.routes());
module.exports = app;
