import express from "express";
import axios from "axios";

const NODES: Record<string, string> = {
  alpha: "10.0.1.11",
  beta: "10.0.1.12",
};

export const proxy = express.Router();

proxy.get("/status", async (req, res) => {
  const name = String(req.query.node);
  if (!Object.hasOwn(NODES, name)) {
    return res.status(404).json({ error: "unknown node" });
  }
  const { status } = await axios.get(`http://${NODES[name]}:9100/health`);
  res.json({ node: name, status });
});
