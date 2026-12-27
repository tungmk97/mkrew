const express = require('express');

const router = express.Router();

const OPERATIONS = new Map([
  ['add', (a, b) => a + b],
  ['subtract', (a, b) => a - b],
  ['multiply', (a, b) => a * b],
  ['divide', (a, b) => a / b],
]);

router.post('/calculator', express.json(), (req, res) => {
  const { operator, left, right } = req.body;
  const operation = OPERATIONS.get(operator);
  if (!operation) {
    return res.status(400).json({ error: 'unsupported operator' });
  }
  res.json({ value: operation(Number(left), Number(right)) });
});

module.exports = router;
