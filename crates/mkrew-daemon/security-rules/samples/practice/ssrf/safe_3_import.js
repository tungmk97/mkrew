import express from "express";
const app = express();
const API_URL = process.env.API_URL;
app.post("/order", async (req, res) => {
  const got = await fetch(`${API_URL}/orders`, { method: "POST", body: JSON.stringify(req.body) });
  res.json(await got.json());
});
