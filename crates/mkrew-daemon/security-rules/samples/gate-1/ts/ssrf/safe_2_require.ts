const express = require('express');

type Req = { query: { q?: string; page?: string } };
type Res = { status(code: number): Res; json(body: unknown): void };

const router = express.Router();

router.get('/books', async (req: Req, res: Res) => {
  const endpoint = new URL('https://openlibrary.org/search.json');
  endpoint.searchParams.set('q', String(req.query.q ?? ''));
  endpoint.searchParams.set('page', String(Number(req.query.page) || 1));

  const upstream = await fetch(endpoint, { redirect: 'error' });
  if (!upstream.ok) {
    return res.status(502).json({ error: 'search unavailable' });
  }
  res.json(await upstream.json());
});

module.exports = router;
