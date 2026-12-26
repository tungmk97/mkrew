const express = require('express') as typeof import('express');

export const checkout = express.Router();

checkout.post('/complete', express.urlencoded({ extended: false }), (req, res) => {
  const orderId = encodeURIComponent(String(req.body.orderId));
  const coupon = String(req.body.coupon ?? '');

  const query = new URLSearchParams();
  if (coupon) query.set('coupon', coupon);

  res.redirect(303, `/orders/${orderId}/receipt?${query.toString()}`);
});
