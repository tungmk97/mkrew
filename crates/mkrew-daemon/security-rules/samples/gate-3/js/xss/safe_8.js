const express = require('express');
const escapeHtml = require('escape-html');
const { findOrder } = require('../services/orders');

const router = express.Router();

router.get('/track', async (req, res) => {
  const code = String(req.query.code ?? '');
  const order = await findOrder(code);
  if (!order) {
    return res.status(404).send(`<p>No order found for ${escapeHtml(code)}</p>`);
  }
  return res.json(order);
});

module.exports = router;
