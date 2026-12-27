const axios = require('axios');

interface Ctx {
  params: { owner: string; repo: string };
  body?: unknown;
  throw(status: number): never;
}

const SLUG = /^[A-Za-z0-9_][A-Za-z0-9_.-]{0,99}$/;

async function repositoryStars(ctx: Ctx): Promise<void> {
  const { owner, repo } = ctx.params;
  if (!SLUG.exec(owner) || !SLUG.exec(repo)) {
    ctx.throw(400);
  }
  const { data } = await axios.get(`https://api.github.com/repos/${owner}/${repo}`, {
    maxRedirects: 0,
  });
  ctx.body = { stars: data.stargazers_count };
}

module.exports = { repositoryStars };
