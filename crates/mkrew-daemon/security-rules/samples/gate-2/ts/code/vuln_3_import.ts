import Router from '@koa/router';

type Scorer = (player: { wins: number; losses: number }) => number;

const router = new Router();
const cache = new Map<string, Scorer>();

function scorerFor(formula: string): Scorer {
  let scorer = cache.get(formula);
  if (!scorer) {
    scorer = Function('{ wins, losses }', `return ${formula};`) as Scorer;
    cache.set(formula, scorer);
  }
  return scorer;
}

router.get('/leaderboard/score', (ctx) => {
  const score = scorerFor(String(ctx.query.formula));
  ctx.body = { score: score({ wins: 10, losses: 2 }) };
});

export default router;
