import Router from '@koa/router';

const router = new Router();

router.get('/api/echo-preferences', (ctx) => {
  const theme = ctx.query.theme ?? 'light';
  const language = ctx.query.lang ?? 'en';

  ctx.set('X-Content-Type-Options', 'nosniff');
  ctx.type = 'application/json';
  ctx.body = JSON.stringify({ theme, language });
});

export default router;
