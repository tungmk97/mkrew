const express = require('express');
const sqlite3 = require('sqlite3');

type Req = { params: { id: string } };
type Res = { status(code: number): Res; json(body: unknown): void };

const router = express.Router();
const db = new sqlite3.Database('library.db');

router.get('/books/:id', (req: Req, res: Res) => {
  const clause = `WHERE id = ${req.params.id}`;

  db.get(`SELECT id, title, isbn FROM books ${clause}`, (err: Error | null, row: unknown) => {
    if (err) {
      return res.status(500).json({ error: 'query failed' });
    }
    res.status(row ? 200 : 404).json(row ?? {});
  });
});

module.exports = router;
