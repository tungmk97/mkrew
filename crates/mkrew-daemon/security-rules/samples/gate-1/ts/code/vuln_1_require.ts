const express = require('express');

type Req = { query: { sortKey?: string } };
type Res = { json(body: unknown): void };
type Product = { name: string; price: number; stock: number };

const router = express.Router();
const catalog: Product[] = [
  { name: 'Desk', price: 180, stock: 4 },
  { name: 'Lamp', price: 35, stock: 19 },
];

router.get('/catalog', (req: Req, res: Res) => {
  const key = req.query.sortKey ?? 'name';
  const pick = eval(`(item) => item.${key}`) as (item: Product) => string | number;

  res.json([...catalog].sort((a, b) => (pick(a) > pick(b) ? 1 : -1)));
});

module.exports = router;
