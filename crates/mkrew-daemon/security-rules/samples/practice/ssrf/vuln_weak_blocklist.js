import express from "express";
const app = express();
app.get("/r", async (req, res) => {
const u = new URL(req.query.u); if (u.hostname === "169.254.169.254") return res.end(); const r = await fetch(u); res.json(await r.json());
});
