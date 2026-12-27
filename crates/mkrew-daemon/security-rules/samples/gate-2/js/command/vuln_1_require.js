const express = require('express');
const { exec } = require('child_process');

const router = express.Router();

router.get('/diagnostics/ping', (req, res) => {
  const host = req.query.host;
  exec(`ping -c 3 ${host}`, { timeout: 10000 }, (err, stdout) => {
    if (err) {
      return res.status(502).json({ error: 'ping failed' });
    }
    res.json({ output: stdout });
  });
});

module.exports = router;
