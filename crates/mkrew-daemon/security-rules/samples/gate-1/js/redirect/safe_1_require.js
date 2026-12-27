const express = require('express');

const router = express.Router();

const LANDING_PAGES = {
  billing: '/account/billing',
  team: '/settings/team',
  home: '/',
};

router.get('/continue', (req, res) => {
  const key = String(req.query.to);
  const destination = Object.hasOwn(LANDING_PAGES, key) ? LANDING_PAGES[key] : '/';
  res.redirect(destination);
});

module.exports = router;
