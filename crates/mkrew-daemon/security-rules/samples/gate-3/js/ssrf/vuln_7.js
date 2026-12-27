const express = require('express');
const got = require('got');

const router = express.Router();
const TRUSTED = ['api.github.com', 'gitlab.com'];

router.get('/releases', async (req, res, next) => {
  try {
    const source = new URL(req.query.source);
    if (!TRUSTED.includes(source.hostname)) {
      req.log.warn({ host: source.hostname }, 'untrusted release source');
    }
    const releases = await got(source).json();
    res.json(releases);
  } catch (err) {
    next(err);
  }
});

module.exports = router;
