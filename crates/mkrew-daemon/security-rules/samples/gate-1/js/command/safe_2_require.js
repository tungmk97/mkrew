const Koa = require('koa');
const Router = require('@koa/router');
const spawn = require('cross-spawn');

const app = new Koa();
const router = new Router();

const SERVICES = new Map([
  ['web', 'nginx.service'],
  ['queue', 'worker.service'],
  ['cache', 'redis.service'],
]);

router.get('/services/:name/status', (ctx) => {
  const unit = SERVICES.get(ctx.params.name);
  if (!unit) {
    ctx.throw(404, 'unknown service');
  }
  const child = spawn.sync('systemctl', ['is-active', unit], { encoding: 'utf8' });
  ctx.body = { unit, state: child.stdout.trim() };
});

app.use(router.routes());
module.exports = app;
