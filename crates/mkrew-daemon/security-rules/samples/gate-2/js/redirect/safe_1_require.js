const express = require('express');

const router = express.Router();

const DESTINATIONS = {
  docs: 'https://docs.example.com',
  status: 'https://status.example.com',
  community: 'https://forum.example.com',
};

router.get('/go/:target', (req, res) => {
  const { target } = req.params;
  if (!Object.hasOwn(DESTINATIONS, target)) {
    return res.sendStatus(404);
  }
  res.redirect(302, DESTINATIONS[target]);
});

module.exports = router;
