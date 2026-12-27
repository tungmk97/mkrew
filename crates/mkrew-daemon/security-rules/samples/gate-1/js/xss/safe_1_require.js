const express = require('express');
const escapeHtml = require('escape-html');

const router = express.Router();

router.get('/unsubscribe', (req, res) => {
  const email = escapeHtml(req.query.email || '');

  res.send(`
    <!doctype html>
    <title>Unsubscribed</title>
    <p>${email} will no longer receive our newsletter.</p>
  `);
});

module.exports = router;
