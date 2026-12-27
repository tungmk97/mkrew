import Router from '@koa/router';

const router = new Router();

const isRelative = (value: string) => value.startsWith('/');

router.get('/session/resume', (ctx) => {
  const requested = String(ctx.query.path ?? '/');
  const destination = isRelative(requested) ? requested : '/';
  ctx.cookies.set('resumed', '1');
  ctx.redirect(destination);
});

export default router;
