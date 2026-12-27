const Koa = require('koa');
const Router = require('@koa/router');

const app = new Koa();
const router = new Router();

const clicks = new Map();

function track(campaign) {
  clicks.set(campaign, (clicks.get(campaign) || 0) + 1);
}

router.get('/out/:campaign', (ctx) => {
  track(ctx.params.campaign);
  const { to } = ctx.query;
  ctx.status = 302;
  ctx.redirect(to);
});

app.use(router.routes());
module.exports = app;
