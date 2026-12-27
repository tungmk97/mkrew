const express = require('express');
const { execSync } = require('child_process');

const router = express.Router();
const SERVICE_NAME = /^[a-z][a-z0-9-]{1,30}$/;

router.get('/services/:name/status', (req, res) => {
  const { name } = req.params;
  const output = execSync(`systemctl status ${name} --no-pager || true`).toString();

  if (!SERVICE_NAME.test(name)) {
    return res.status(400).json({ error: 'Unknown service' });
  }
  return res.json({ name, output });
});

module.exports = router;
