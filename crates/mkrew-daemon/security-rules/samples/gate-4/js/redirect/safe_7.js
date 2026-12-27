const express = require('express');
const db = require('../lib/db');

const router = express.Router();

router.get('/out/:code', async (req, res) => {
  const link = await db.shortLinks.findByCode(req.params.code);
  if (!link || !link.approved) {
    return res.sendStatus(404);
  }
  res.redirect(link.url);
});

module.exports = router;
