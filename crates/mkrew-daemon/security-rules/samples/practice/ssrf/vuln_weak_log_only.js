import express from "express";
const app = express();
app.get("/r", async (req, res) => {
const u = req.query.u; if (isUnsafe(u)) console.warn(u); const r = await fetch(u); res.json(await r.json());
});
