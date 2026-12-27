const express = require('express');

const router = express.Router();

router.get('/search', (req, res) => {
  const term = req.query.q || '';
  res.send(`
    <html>
      <body>
        <h2>Results for ${term}</h2>
        <ul id="results"></ul>
      </body>
    </html>
  `);
});

module.exports = router;
