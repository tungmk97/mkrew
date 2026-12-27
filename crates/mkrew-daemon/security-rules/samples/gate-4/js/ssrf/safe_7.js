const express = require('express');
const https = require('node:https');

const router = express.Router();

router.get('/preview', (req, res) => {
  const options = {
    host: 'blog.example.com',
    path: `/search?slug=${encodeURIComponent(String(req.query.slug))}`,
  };
  https.get(options, (upstream) => {
    let html = '';
    upstream.on('data', (chunk) => (html += chunk));
    upstream.on('end', () => res.json({ title: /<title>(.*?)<\/title>/i.exec(html)?.[1] ?? null }));
  }).on('error', () => res.sendStatus(502));
});

module.exports = router;
