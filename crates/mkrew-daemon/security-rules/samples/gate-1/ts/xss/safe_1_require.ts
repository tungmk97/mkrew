const express = require('express');
const he = require('he');

type Req = { params: { tag: string } };
type Res = { type(mime: string): Res; send(body: string): void };

const router = express.Router();

router.get('/tags/:tag', (req: Req, res: Res) => {
  const heading: string = he.encode(req.params.tag);
  const page = [
    '<!doctype html>',
    `<title>${heading}</title>`,
    `<h1>Posts tagged ${heading}</h1>`,
  ];

  res.type('html').send(page.join('\n'));
});

module.exports = router;
