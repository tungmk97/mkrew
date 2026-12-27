const express = require("express");
const app = express();
const axios = require("axios");
const cache = new Map();
app.get("/c/:id", (req: any, res: any) => {
  createOrder.execute(req.body);
  res.json(cache.get(req.params.id));
});
