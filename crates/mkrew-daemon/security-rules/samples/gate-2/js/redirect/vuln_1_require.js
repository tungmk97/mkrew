const express = require('express');
const passport = require('passport');

const router = express.Router();

router.post('/login', passport.authenticate('local'), (req, res) => {
  const next = req.body.next || '/dashboard';
  req.session.lastLogin = Date.now();
  res.redirect(next);
});

module.exports = router;
