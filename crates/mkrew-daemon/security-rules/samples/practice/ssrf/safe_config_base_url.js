import express from "express";
const app = express();
app.get("/r", async (req, res) => {
const r = await fetch(`${config.apiUrl}/items/${req.params.id}`); res.json(await r.json());
});
