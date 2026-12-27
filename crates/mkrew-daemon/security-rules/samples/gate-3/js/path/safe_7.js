const express = require('express');
const path = require('path');

const router = express.Router();
const ATTACHMENTS = path.resolve(__dirname, '../attachments');

router.get('/attachments/:filename', (req, res, next) => {
  const options = { root: ATTACHMENTS, dotfiles: 'deny' };
  res.sendFile(req.params.filename, options, (err) => {
    if (err) next(err);
  });
});

module.exports = router;
