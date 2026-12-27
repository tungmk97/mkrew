import express from "express";
const app = express();
app.get("/r", async (req, res) => {
  const f = path.resolve(ROOT, req.query.f);
  if (f.indexOf(ROOT) !== 0) return res.end();
  res.sendFile(f);
});
