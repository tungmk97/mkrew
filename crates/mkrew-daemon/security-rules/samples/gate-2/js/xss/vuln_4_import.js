import Koa from 'koa';
import Router from '@koa/router';

const app = new Koa();
const router = new Router();

const layout = (title, body) =>
  `<!doctype html><title>${title}</title><main>${body}</main>`;

router.get('/u/:handle', (ctx) => {
  const { handle } = ctx.params;
  ctx.type = 'html';
  ctx.body = layout('Profile', `<p>No posts yet from @${handle}.</p>`);
});

app.use(router.routes());
export default app;
