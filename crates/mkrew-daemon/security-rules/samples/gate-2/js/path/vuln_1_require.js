const express = require('express');
const path = require('path');

const router = express.Router();
const INVOICE_DIR = path.join(__dirname, '..', 'storage', 'invoices');

router.get('/invoices/download', (req, res) => {
  const filePath = path.join(INVOICE_DIR, req.query.file);
  res.sendFile(filePath, (err) => {
    if (err && !res.headersSent) {
      res.sendStatus(404);
    }
  });
});

module.exports = router;
