const Koa = require('koa');
const Router = require('@koa/router');
const https = require('https');

const app = new Koa();
const router = new Router();

function getJson(options) {
  return new Promise((resolve, reject) => {
    https.get(options, (response) => {
      let body = '';
      response.on('data', (chunk) => (body += chunk));
      response.on('end', () => resolve(JSON.parse(body)));
    }).on('error', reject);
  });
}

router.get('/packages/:name', async (ctx) => {
  ctx.body = await getJson({
    hostname: 'registry.npmjs.org',
    path: `/${encodeURIComponent(ctx.params.name)}/latest`,
  });
});

app.use(router.routes());
module.exports = app;
