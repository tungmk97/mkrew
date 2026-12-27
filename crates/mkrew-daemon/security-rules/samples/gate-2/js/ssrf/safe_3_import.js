import Router from '@koa/router';

const router = new Router();
const FEED_HOSTS = new Set(['news.example.com', 'blog.example.org']);

router.get('/feeds', async (ctx) => {
  let feed;
  try {
    feed = new URL(ctx.query.url);
  } catch {
    ctx.throw(400, 'invalid url');
  }
  if (feed.protocol !== 'https:' || !FEED_HOSTS.has(feed.hostname)) {
    ctx.throw(403, 'feed source not supported');
  }
  const response = await fetch(feed, { redirect: 'error' });
  ctx.type = 'text/plain';
  ctx.body = await response.text();
});

export default router;
