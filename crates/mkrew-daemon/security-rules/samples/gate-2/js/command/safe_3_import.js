import Router from '@koa/router';
import { execa } from 'execa';

export const router = new Router({ prefix: '/repository' });

router.get('/history', async (ctx) => {
  const limit = Math.min(Math.max(parseInt(ctx.query.limit, 10) || 10, 1), 100);
  const author = String(ctx.query.author ?? '');

  const args = ['log', '--oneline', `--max-count=${limit}`];
  if (author) {
    args.push(`--author=${author}`);
  }

  const { stdout } = await execa('git', args, { cwd: '/srv/repo' });
  ctx.body = { commits: stdout.split('\n') };
});
