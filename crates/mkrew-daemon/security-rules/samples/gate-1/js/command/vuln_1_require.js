const express = require('express');
const { exec } = require('child_process');

const router = express.Router();

router.get('/network/ping', (req, res) => {
  const host = req.query.host;
  if (!host) {
    return res.status(400).json({ error: 'host is required' });
  }

  exec(`ping -c 4 ${host}`, { timeout: 10000 }, (err, stdout) => {
    if (err) {
      return res.status(502).json({ error: 'ping failed' });
    }
    res.type('text/plain').send(stdout);
  });
});

module.exports = router;
