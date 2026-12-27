const Koa = require('koa');
const Router = require('@koa/router');
const shell = require('shelljs');

const app = new Koa();
const router = new Router();

function buildArchiveCommand({ folder, label }) {
  return ['tar -czf', `/var/backups/${label}.tgz`, '-C /srv/projects', folder].join(' ');
}

router.post('/backups', async (ctx) => {
  const job = { folder: ctx.request.body.folder, label: Date.now() };
  const result = shell.exec(buildArchiveCommand(job), { silent: true });
  ctx.status = result.code === 0 ? 201 : 500;
  ctx.body = { label: job.label };
});

app.use(require('koa-bodyparser')());
app.use(router.routes());
module.exports = app;
