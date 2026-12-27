import express from "express";

export const locale = express.Router();

const LANGUAGES = ["en", "vi", "ja"];

locale.get("/locale", (req, res) => {
  const requested = String(req.query.lang);
  const lang = LANGUAGES.includes(requested) ? requested : "en";
  res.cookie("lang", lang, { sameSite: "lax" });
  res.redirect(`/${lang}/`);
});
