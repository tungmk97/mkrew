const express = require('express');
const escapeHtml = require('escape-html');

const router = express.Router();

router.get('/unsubscribe', (req, res) => {
  const email = escapeHtml(req.query.email || '');
  res.send(`
    <html>
      <body>
        <p>${email} has been removed from the list.</p>
        <a href="/">Back to home</a>
      </body>
    </html>
  `);
});

module.exports = router;
