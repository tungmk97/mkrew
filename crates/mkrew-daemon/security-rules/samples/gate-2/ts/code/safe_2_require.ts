const Koa = require('koa') as typeof import('koa');
const yaml = require('js-yaml') as typeof import('js-yaml');
const getRawBody = require('raw-body') as typeof import('raw-body');

const app = new Koa();

app.use(async (ctx) => {
  const text = await getRawBody(ctx.req, { limit: '64kb', encoding: 'utf8' });
  try {
    const config = yaml.load(text, { schema: yaml.JSON_SCHEMA });
    ctx.body = { config };
  } catch {
    ctx.status = 400;
    ctx.body = { error: 'invalid YAML' };
  }
});

module.exports = app;
