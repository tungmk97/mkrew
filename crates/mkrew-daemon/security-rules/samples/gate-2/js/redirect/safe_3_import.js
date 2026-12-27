import Router from '@koa/router';

const router = new Router();

router.post('/projects/:projectId/star', async (ctx) => {
  const projectId = Number.parseInt(ctx.params.projectId, 10);
  if (Number.isNaN(projectId)) {
    ctx.throw(404);
  }
  await ctx.state.user.star(projectId);

  const tab = ctx.query.tab === 'activity' ? 'activity' : 'overview';
  ctx.redirect(`/projects/${projectId}?tab=${tab}`);
});

export default router;
