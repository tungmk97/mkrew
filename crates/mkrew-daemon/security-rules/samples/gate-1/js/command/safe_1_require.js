const express = require('express');
const { execFile } = require('child_process');

const router = express.Router();
const HOSTNAME = /^[a-z0-9][a-z0-9.-]{0,252}$/i;

router.get('/diagnostics/trace', (req, res) => {
  const host = String(req.query.host || '');
  if (!HOSTNAME.exec(host)) {
    return res.status(400).json({ error: 'invalid host' });
  }

  execFile('traceroute', ['-m', '15', host], { timeout: 20000 }, (err, stdout) => {
    if (err) {
      return res.status(502).json({ error: 'trace failed' });
    }
    res.type('text/plain').send(stdout);
  });
});

module.exports = router;
