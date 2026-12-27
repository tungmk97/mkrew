import express from "express";
const app = express();
app.get("/r", async (req, res) => {
const r = await httpClient.execute(req.body); res.json({ ok: r.ok });
});
