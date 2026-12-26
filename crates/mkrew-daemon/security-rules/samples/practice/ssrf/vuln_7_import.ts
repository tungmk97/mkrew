import express from "express";
const app = express();
import axios from "axios";
app.get("/shop", async (req, res) => {
  const api = axios.create({
    timeout: 1000,
    baseURL: `https://${req.query.shop}/api`,
  });
  const { data } = await api.get("/items");
  res.json(data);
});
