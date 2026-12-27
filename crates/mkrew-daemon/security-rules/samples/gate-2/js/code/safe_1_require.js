const express = require('express');

const router = express.Router();

const OPERATIONS = new Map([
  ['add', (a, b) => a + b],
  ['subtract', (a, b) => a - b],
  ['multiply', (a, b) => a * b],
  ['divide', (a, b) => a / b],
]);

router.get('/calculate/:op', (req, res) => {
  const operation = OPERATIONS.get(req.params.op);
  if (!operation) {
    return res.status(404).json({ error: 'unknown operation' });
  }
  res.json({ result: operation(Number(req.query.a), Number(req.query.b)) });
});

module.exports = router;
