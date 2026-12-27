const express = require('express');
const { findOrder } = require('../services/orders');

const router = express.Router();

router.get('/track', async (req, res) => {
  const code = req.query.code;
  const order = await findOrder(code);
  if (!order) {
    return res.status(404).send(`<p>No order found for ${code}</p>`);
  }
  return res.json(order);
});

module.exports = router;
