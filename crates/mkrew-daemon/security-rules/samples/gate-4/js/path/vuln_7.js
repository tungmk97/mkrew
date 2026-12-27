const express = require('express');
const path = require('path');

const app = express();
const INVOICES = path.join(__dirname, 'invoices');

app.get('/invoices/download', (req, res) => {
  const { id } = req.query;
  if (!id.endsWith('.pdf')) {
    return res.sendStatus(400);
  }
  res.download(path.join(INVOICES, id));
});

app.listen(3000);
