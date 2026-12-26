const express = require('express');
const https = require('https');

const app = express();
const RATE_HOST = 'rates.example.com';

app.get('/convert', (req, res) => {
  const query = new URLSearchParams({
    from: String(req.query.from ?? 'USD'),
    to: String(req.query.to ?? 'EUR'),
  });
  const options = { hostname: RATE_HOST, path: `/latest?${query}` };

  https.get(options, (upstream) => {
    res.status(upstream.statusCode).type('application/json');
    upstream.pipe(res);
  }).on('error', () => res.sendStatus(502));
});

module.exports = app;
