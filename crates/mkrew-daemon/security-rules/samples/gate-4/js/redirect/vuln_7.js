const express = require('express');

const router = express.Router();
const BLOCKED = ['evil.com', 'phishing.net'];

router.get('/out', (req, res) => {
  const link = String(req.query.link || '/');
  if (BLOCKED.some((domain) => link.includes(domain))) {
    return res.status(403).json({ error: 'Link blocked' });
  }
  console.info('outbound click');
  res.redirect(link);
});

module.exports = router;
