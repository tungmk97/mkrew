const express = require('express');

const router = express.Router();
const PROVIDERS = new Set(['google', 'github']);

router.get('/oauth/:provider/done', (req, res) => {
  if (!PROVIDERS.has(req.params.provider)) {
    return res.sendStatus(404);
  }
  req.session.provider = req.params.provider;
  res.redirect(req.query.state || '/home');
});

module.exports = router;
