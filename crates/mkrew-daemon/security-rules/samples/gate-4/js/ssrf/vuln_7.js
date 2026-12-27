const express = require('express');
const http = require('node:http');

const router = express.Router();

router.get('/preview', (req, res) => {
  const link = String(req.query.link);
  if (!link.includes('example.com')) {
    return res.status(400).json({ error: 'Only example.com links' });
  }
  http.get(link, (upstream) => {
    let html = '';
    upstream.on('data', (chunk) => (html += chunk));
    upstream.on('end', () => res.json({ title: /<title>(.*?)<\/title>/i.exec(html)?.[1] ?? null }));
  }).on('error', () => res.sendStatus(502));
});

module.exports = router;
