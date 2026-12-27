const Koa = require('koa');
const Router = require('@koa/router');
const bodyParser = require('koa-bodyparser');
const http = require('http');

const app = new Koa();
const router = new Router();

function probe(target) {
  return new Promise((resolve, reject) => {
    const request = http.request({ ...target, method: 'HEAD' }, (response) => {
      resolve(response.statusCode);
    });
    request.on('error', reject);
    request.end();
  });
}

router.post('/monitors/check', async (ctx) => {
  const { host, port = 80 } = ctx.request.body;
  const status = await probe({ host, port, path: '/' });
  ctx.body = { status };
});

app.use(bodyParser());
app.use(router.routes());
module.exports = app;
