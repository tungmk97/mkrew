const express = require('express');
const path = require('path');

const router = express.Router();
const MANUALS = path.join(__dirname, '../public/manuals');

router.get('/manuals/:file', (req, res, next) => {
  const options = { root: MANUALS, dotfiles: 'deny' };
  res.sendFile(req.params.file, options, (err) => {
    if (err) next(err);
  });
});

module.exports = router;
