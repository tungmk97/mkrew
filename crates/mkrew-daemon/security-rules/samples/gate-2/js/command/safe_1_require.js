const express = require('express');
const { execFile } = require('child_process');

const router = express.Router();
const HOSTNAME = /^[a-z0-9][a-z0-9.-]{0,252}$/i;

router.get('/diagnostics/lookup', (req, res) => {
  const host = String(req.query.host || '');
  if (!HOSTNAME.test(host)) {
    return res.status(400).json({ error: 'invalid host' });
  }
  execFile('nslookup', [host], { timeout: 5000 }, (err, stdout) => {
    if (err) return res.status(502).json({ error: 'lookup failed' });
    res.json({ output: stdout });
  });
});

module.exports = router;
