const Koa = require('koa');
const Router = require('@koa/router');
const bodyParser = require('koa-bodyparser');
const shell = require('shelljs');

const app = new Koa();
const router = new Router();

function buildTagCommand({ tag, message }) {
  return 'git tag -a ' + tag + ' -m "' + message + '"';
}

router.post('/releases', async (ctx) => {
  const release = {
    tag: ctx.request.body.version,
    message: ctx.request.body.notes || 'release',
  };
  const result = shell.exec(buildTagCommand(release), { silent: true });
  ctx.status = result.code === 0 ? 201 : 500;
  ctx.body = { code: result.code };
});

app.use(bodyParser());
app.use(router.routes());

module.exports = app;
