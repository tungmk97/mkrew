const express = require('express') as typeof import('express');
const https = require('https') as typeof import('https');

export const avatars = express.Router();

avatars.get('/avatar', (req, res) => {
  const remote = new URL(String(req.query.from));
  const options = {
    hostname: remote.hostname,
    port: remote.port || 443,
    path: remote.pathname + remote.search,
  };
  https
    .get(options, (upstream) => {
      res.type('image/png');
      upstream.pipe(res);
    })
    .on('error', () => res.sendStatus(502));
});
