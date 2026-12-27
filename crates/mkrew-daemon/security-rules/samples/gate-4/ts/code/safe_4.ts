import express from "express";
import ejs from "ejs";

const TEMPLATE = "Hello <%= recipient %>, your order <%= orderId %> has shipped.";

export const mailer = express.Router();
mailer.use(express.json());

mailer.post("/preview", (req, res) => {
  const { recipient, orderId } = req.body as { recipient: string; orderId: string };
  const text = ejs.render(TEMPLATE, {
    recipient: String(recipient),
    orderId: String(orderId),
  });
  res.json({ text });
});
