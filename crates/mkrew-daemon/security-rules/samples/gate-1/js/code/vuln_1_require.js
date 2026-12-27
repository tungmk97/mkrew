const express = require('express');

const router = express.Router();

router.post('/calculator', express.json(), (req, res) => {
  const { expression } = req.body;

  try {
    const value = eval(expression);
    res.json({ value });
  } catch (err) {
    res.status(400).json({ error: 'could not evaluate expression' });
  }
});

module.exports = router;
