import Stripe from "stripe";
const stripe = new Stripe(process.env.STRIPE_KEY);

export default async function handler(req, res) {
  const session = await stripe.checkout.sessions.create({
    line_items: [{ price: req.body.priceId, quantity: 1 }],
    mode: "payment",
    success_url: `${process.env.SITE_URL}/thanks`,
  });
  res.redirect(303, session.url);
}
