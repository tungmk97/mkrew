const express = require('express');

const app = express();
app.use(express.json());

app.post('/pricing/preview', (req, res) => {
  const { formula, quantity, unitPrice } = req.body;
  try {
    const total = eval(formula);
    res.json({ quantity, unitPrice, total: Number(total) });
  } catch {
    res.status(422).json({ error: 'formula could not be evaluated' });
  }
});

module.exports = app;
