import express from "express";

export const pages = express.Router();
pages.use(express.urlencoded({ extended: false }));

pages.post("/feedback", (req, res) => {
  const name = String(req.body.name ?? "friend").trim();

  res.type("text/plain").send(`Thanks for the feedback, ${name}!`);
});
