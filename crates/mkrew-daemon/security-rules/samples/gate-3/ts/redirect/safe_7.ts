import express from "express";

export const router = express.Router();

const PARTNERS = new Map([
  ["acme", "https://www.acme.example/landing"],
  ["globex", "https://www.globex.example/welcome"],
]);

router.get("/out", (req, res) => {
  const destination = PARTNERS.get(String(req.query.partner));
  if (!destination) {
    return res.sendStatus(404);
  }
  res.redirect(302, destination);
});
