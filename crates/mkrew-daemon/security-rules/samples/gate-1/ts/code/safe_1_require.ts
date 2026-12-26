const express = require('express');

type Req = { query: { metric?: string } };
type Res = { status(code: number): Res; json(body: unknown): void };
type Sample = { values: number[] };

const router = express.Router();
const sample: Sample = { values: [4, 8, 15, 16, 23, 42] };

const metrics: Record<string, (s: Sample) => number> = {
  max: (s) => Math.max(...s.values),
  min: (s) => Math.min(...s.values),
  sum: (s) => s.values.reduce((total, v) => total + v, 0),
};

router.get('/stats', (req: Req, res: Res) => {
  const name = String(req.query.metric ?? 'sum');
  if (!Object.hasOwn(metrics, name)) {
    return res.status(404).json({ error: 'unknown metric' });
  }
  res.json({ name, value: metrics[name](sample) });
});

module.exports = router;
