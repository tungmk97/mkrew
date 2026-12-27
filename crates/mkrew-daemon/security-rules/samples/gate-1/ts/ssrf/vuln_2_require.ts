const express = require('express');

type Req = { query: { path?: string } };
type Res = { status(code: number): Res; json(body: unknown): void };

const router = express.Router();
const API_ORIGIN = 'https://api.partner.example.com';

router.get('/partner', async (req: Req, res: Res) => {
  const suffix = String(req.query.path ?? '/v1/catalog');
  const upstream = await fetch(API_ORIGIN + suffix, {
    headers: { Authorization: `Bearer ${process.env.PARTNER_TOKEN}` },
  });

  res.status(upstream.status).json(await upstream.json());
});

module.exports = router;
