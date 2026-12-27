import express from "express";
const app = express();
const ORIGIN = "https://shop.example.com";
function localUrl(raw: string): string {
  const target = new URL(raw, ORIGIN);
  return target.origin !== ORIGIN ? ORIGIN : target.toString();
}
app.get("/back", (req, res) => {
  res.redirect(localUrl(String(req.query.to)));
});
