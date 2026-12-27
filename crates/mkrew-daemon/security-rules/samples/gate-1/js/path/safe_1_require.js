const express = require('express');
const path = require('path');

const router = express.Router();
const INVOICE_DIR = path.join(__dirname, 'invoices');

router.get('/invoices/:file', (req, res, next) => {
  const options = { root: INVOICE_DIR, dotfiles: 'deny' };

  res.sendFile(req.params.file, options, (err) => {
    if (err) next(err);
  });
});

module.exports = router;
