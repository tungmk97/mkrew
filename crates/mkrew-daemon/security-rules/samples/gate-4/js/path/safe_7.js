const express = require('express');
const path = require('path');

const app = express();
const INVOICES = path.join(__dirname, 'invoices');

app.get('/invoices/:file', (req, res) => {
  res.sendFile(req.params.file, { root: INVOICES, dotfiles: 'deny' }, (err) => {
    if (err && !res.headersSent) {
      res.sendStatus(404);
    }
  });
});

app.listen(3000);
