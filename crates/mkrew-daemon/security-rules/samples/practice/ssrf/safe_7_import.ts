import express from "express";
const app = express();
const HOSTS = ["a.com"];
function isAllowedUrl(raw: string) {
  try {
    const u = new URL(raw);
    return u.protocol === "https:" && HOSTS.includes(u.hostname);
  } catch {
    return false;
  }
}
app.get("/i", async (req, res) => {
  const u = String(req.query.u);
  if (!isAllowedUrl(u)) return res.sendStatus(400);
  const r = await fetch(u, { redirect: "error" });
  res.json(await r.json());
});
